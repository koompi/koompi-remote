//! Rendezvous control connections: registration, keepalive and Connect brokering.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Instant;

use bytes::Bytes;
use futures::{SinkExt, StreamExt};
use kr_net::verify_register_signature;
use kr_proto::rendezvous::{ClientMsg, ConnectFailure, ErrorCode, ServerMsg};
use kr_proto::{PROTOCOL_VERSION, PeerId};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TrySendError;
use tokio_util::codec::{Framed, LengthDelimitedCodec};
use tracing::Instrument;

use crate::bindings::{Claim, now_ms, short_key};
use crate::ratelimit::lock;
use crate::stats::bump;
use crate::{ClientTransport, ConnGuard, RegisterOutcome, Shared, TokenState, token_tag};

type Conn<S> = Framed<S, LengthDelimitedCodec>;

/// Outbound queue per peer (Incoming offers from other connections).
const PEER_QUEUE: usize = 32;
/// Close a connection after this many undecodable messages.
const MAX_MALFORMED: u32 = 3;
const WRITE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);

/// Serve one control connection. `stream` is a TCP socket or an upgraded
/// WebSocket; `addr` is the client's address (for WebSocket via a trusted
/// proxy: the forwarded client IP, port 0), used for logs and rate limits.
pub(crate) async fn handle<S>(
    shared: Arc<Shared>,
    stream: S,
    addr: SocketAddr,
    mut guard: ConnGuard,
    transport: ClientTransport,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send,
{
    guard.count_as_socket();
    let conn_id = shared.next_conn_id();
    let span = tracing::info_span!(
        "rendezvous",
        %addr,
        conn = conn_id,
        transport = ?transport,
        peer = tracing::field::Empty
    );
    async move {
        match serve(&shared, stream, addr, conn_id, transport).await {
            Ok(()) => tracing::debug!("connection closed"),
            Err(e) => tracing::debug!(error = %e, "connection closed with error"),
        }
        drop(guard);
    }
    .instrument(span)
    .await
}

#[derive(Debug, thiserror::Error)]
enum ConnError {
    #[error("i/o: {0}")]
    Io(#[from] std::io::Error),
    #[error("encode: {0}")]
    Encode(kr_proto::ProtoError),
    #[error("write timed out")]
    WriteTimeout,
}

async fn send<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut Conn<S>,
    msg: &ServerMsg,
) -> Result<(), ConnError> {
    let bytes = kr_proto::encode(msg).map_err(ConnError::Encode)?;
    tokio::time::timeout(WRITE_TIMEOUT, conn.send(Bytes::from(bytes)))
        .await
        .map_err(|_| ConnError::WriteTimeout)??;
    Ok(())
}

async fn send_error<S: AsyncRead + AsyncWrite + Unpin>(
    conn: &mut Conn<S>,
    code: ErrorCode,
    message: impl Into<String>,
) -> Result<(), ConnError> {
    send(
        conn,
        &ServerMsg::Error {
            code,
            message: message.into(),
        },
    )
    .await
}

async fn serve<S: AsyncRead + AsyncWrite + Unpin>(
    shared: &Arc<Shared>,
    stream: S,
    addr: SocketAddr,
    conn_id: u64,
    transport: ClientTransport,
) -> Result<(), ConnError> {
    let mut conn = Framed::new(stream, kr_net::framing::control_codec());

    // 1. Challenge.
    let mut challenge = [0u8; 32];
    if getrandom::fill(&mut challenge).is_err() {
        tracing::error!("OS RNG failure; refusing connection");
        return send_error(&mut conn, ErrorCode::Internal, "server RNG failure").await;
    }
    send(
        &mut conn,
        &ServerMsg::Hello {
            version: PROTOCOL_VERSION,
            challenge,
        },
    )
    .await?;

    // 2. Register (signature over the challenge).
    let frame = match tokio::time::timeout(shared.cfg.handshake_timeout, conn.next()).await {
        Err(_) => {
            tracing::debug!("no Register before timeout");
            return Ok(());
        }
        Ok(None) => return Ok(()),
        Ok(Some(Err(e))) => return Err(e.into()),
        Ok(Some(Ok(frame))) => frame,
    };
    let (version, public_key, signature) = match kr_proto::decode::<ClientMsg>(&frame) {
        Ok(ClientMsg::Register {
            version,
            public_key,
            signature,
        }) => (version, public_key, signature),
        Ok(_) => return send_error(&mut conn, ErrorCode::NotRegistered, "register first").await,
        Err(_) => {
            tracing::debug!("malformed Register");
            return send_error(&mut conn, ErrorCode::Malformed, "expected Register").await;
        }
    };
    if version != PROTOCOL_VERSION {
        tracing::info!(client_version = version, "protocol version mismatch");
        return send_error(
            &mut conn,
            ErrorCode::VersionMismatch,
            format!("server speaks protocol version {PROTOCOL_VERSION}, client sent {version}"),
        )
        .await;
    }
    if verify_register_signature(&public_key, &challenge, &signature).is_err() {
        tracing::info!("bad registration signature");
        return send_error(
            &mut conn,
            ErrorCode::BadSignature,
            "challenge signature is invalid",
        )
        .await;
    }
    let id = (shared.cfg.id_for_key)(&public_key);
    tracing::Span::current().record("peer", tracing::field::display(id));

    // First-come key binding (persistent): refuse other keys for this ID even
    // while its owner is offline, until the binding expires.
    let store = shared.bindings.clone();
    let claim = match tokio::task::spawn_blocking(move || store.claim(id, &public_key, now_ms()))
        .await
    {
        Ok(Ok(claim)) => claim,
        Ok(Err(e)) => {
            tracing::error!(error = %e, "could not persist ID binding; refusing registration");
            return send_error(&mut conn, ErrorCode::Internal, "server storage unavailable").await;
        }
        Err(e) => {
            tracing::error!(error = %e, "ID binding task failed");
            return send_error(&mut conn, ErrorCode::Internal, "internal error").await;
        }
    };
    match claim {
        Claim::Conflict {
            owner_key,
            last_seen_ms,
            owner_online,
        } => {
            bump(&shared.stats.refused_id_conflict);
            tracing::warn!(
                key = %short_key(&public_key),
                owner_key = %short_key(&owner_key),
                owner_online,
                owner_last_seen_secs_ago = now_ms().saturating_sub(last_seen_ms) / 1000,
                "ID is bound to a different key; registration refused"
            );
            return send_error(
                &mut conn,
                ErrorCode::IdConflict,
                "this ID is bound to a different key",
            )
            .await;
        }
        Claim::New => tracing::info!(key = %short_key(&public_key), "new ID binding"),
        Claim::Rebound => {
            tracing::warn!(key = %short_key(&public_key), "expired ID binding re-assigned to a new key")
        }
        Claim::Owner => {}
    }
    let _binding = BindingHold {
        shared: shared.clone(),
        id,
        key: public_key,
    };

    let (tx, mut rx) = mpsc::channel(PEER_QUEUE);
    match shared.register(id, public_key, conn_id, transport, tx) {
        RegisterOutcome::Conflict => {
            bump(&shared.stats.refused_id_conflict);
            tracing::warn!(key = %short_key(&public_key), "ID is held online by a different key");
            return send_error(
                &mut conn,
                ErrorCode::IdConflict,
                "this ID is in use by a different key",
            )
            .await;
        }
        RegisterOutcome::Replaced => tracing::info!("registered (replaced an older connection)"),
        RegisterOutcome::New => tracing::info!("registered"),
    }
    let _registration = Registration {
        shared: shared.clone(),
        id,
        conn_id,
    };
    send(&mut conn, &ServerMsg::Registered { id }).await?;

    // 3. Control loop.
    let idle_timeout = shared.cfg.client_idle_timeout;
    let idle = tokio::time::sleep(idle_timeout);
    tokio::pin!(idle);
    let mut malformed = 0u32;
    loop {
        tokio::select! {
            frame = conn.next() => {
                let frame = match frame {
                    None => return Ok(()),
                    Some(Err(e)) => return Err(e.into()),
                    Some(Ok(frame)) => frame,
                };
                idle.as_mut().reset(tokio::time::Instant::now() + idle_timeout);
                match kr_proto::decode::<ClientMsg>(&frame) {
                    Ok(ClientMsg::Ping { nonce }) => send(&mut conn, &ServerMsg::Pong { nonce }).await?,
                    Ok(ClientMsg::Pong { .. }) => {}
                    Ok(ClientMsg::Register { .. }) => {
                        send_error(&mut conn, ErrorCode::Malformed, "already registered").await?;
                    }
                    Ok(ClientMsg::Connect { request_id, target }) => {
                        let reply = broker(shared, id, &public_key, addr, transport, request_id, target);
                        send(&mut conn, &reply).await?;
                    }
                    Err(_) => {
                        malformed += 1;
                        tracing::debug!(malformed, "undecodable client message");
                        send_error(&mut conn, ErrorCode::Malformed, "undecodable or unsupported message").await?;
                        if malformed >= MAX_MALFORMED {
                            return Ok(());
                        }
                    }
                }
            }
            msg = rx.recv() => match msg {
                Some(msg) => send(&mut conn, &msg).await?,
                None => {
                    tracing::info!("superseded by a newer connection with the same key");
                    return send_error(&mut conn, ErrorCode::IdConflict, "this ID signed in from another connection").await;
                }
            },
            _ = &mut idle => {
                tracing::info!("idle timeout");
                return Ok(());
            }
        }
    }
}

/// Marks this registration of the binding as ended (updates last-seen).
struct BindingHold {
    shared: Arc<Shared>,
    id: PeerId,
    key: [u8; 32],
}

impl Drop for BindingHold {
    fn drop(&mut self) {
        self.shared.bindings.release(self.id, &self.key, now_ms());
    }
}

/// Unregisters on drop (only if this connection still owns the entry).
struct Registration {
    shared: Arc<Shared>,
    id: PeerId,
    conn_id: u64,
}

impl Drop for Registration {
    fn drop(&mut self) {
        self.shared.unregister(self.id, self.conn_id);
        tracing::info!("unregistered");
    }
}

/// Handle `Connect`: returns the reply for the viewer, and on success has
/// already queued `Incoming` for the host.
fn broker(
    shared: &Shared,
    from: PeerId,
    from_public_key: &[u8; 32],
    addr: SocketAddr,
    from_transport: ClientTransport,
    request_id: u32,
    target: PeerId,
) -> ServerMsg {
    let fail = |reason: ConnectFailure| {
        match reason {
            ConnectFailure::RateLimited => bump(&shared.stats.refused_rate_limited),
            ConnectFailure::PeerOffline => bump(&shared.stats.refused_target_offline),
            _ => {}
        }
        tracing::info!(%target, ?reason, "connect failed");
        ServerMsg::ConnectFailed { request_id, reason }
    };
    if !shared.connect_limiter.check(addr.ip()) {
        return fail(ConnectFailure::RateLimited);
    }
    if target == from {
        return fail(ConnectFailure::SelfConnect);
    }
    let Some((target_public_key, target_transport, host_tx)) = lock(&shared.registry)
        .get(&target)
        .map(|e| (e.public_key, e.transport, e.tx.clone()))
    else {
        return fail(ConnectFailure::PeerOffline);
    };

    let mut token = [0u8; 16];
    if getrandom::fill(&mut token).is_err() {
        tracing::error!("OS RNG failure");
        return fail(ConnectFailure::ServerBusy);
    }
    {
        // Bound brokered-but-unpaired connects so nobody can keep a host busy
        // with offers that are never completed.
        let cfg = &shared.cfg;
        let over = |(per_target, per_pair): (usize, usize)| {
            (cfg.max_pending_per_target != 0 && per_target >= cfg.max_pending_per_target)
                || (cfg.max_pending_per_pair != 0 && per_pair >= cfg.max_pending_per_pair)
        };
        let mut tokens = lock(&shared.tokens);
        if over(tokens.pending(from, target)) {
            tokens.expire(shared.unclaimed_token_ttl(), shared.token_max_age());
            let (per_target, per_pair) = tokens.pending(from, target);
            if over((per_target, per_pair)) {
                drop(tokens);
                tracing::info!(%target, per_target, per_pair, "too many pending connects");
                return fail(ConnectFailure::RateLimited);
            }
        }
        tokens.insert(
            token,
            TokenState {
                created: Instant::now(),
                initiator_claimed: false,
                responder_claimed: false,
                requester: from,
                target,
            },
        );
    }
    // Each side is told a relay on its own transport; the relay pairs them anyway.
    let incoming = ServerMsg::Incoming {
        from,
        from_public_key: *from_public_key,
        token,
        relay: shared.relay_for(target_transport),
    };
    if let Err(e) = host_tx.try_send(incoming) {
        lock(&shared.tokens).remove(&token);
        return fail(match e {
            TrySendError::Full(_) => ConnectFailure::ServerBusy,
            TrySendError::Closed(_) => ConnectFailure::PeerOffline,
        });
    }
    bump(&shared.stats.connects_total);
    tracing::info!(%target, token = %token_tag(&token), "connect brokered");
    ServerMsg::ConnectReady {
        request_id,
        target_public_key,
        token,
        relay: shared.relay_for(from_transport),
    }
}
