//! Rendezvous client: persistent, auto-reconnecting control connection.

use std::collections::HashMap;
use std::fmt;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures::{SinkExt, StreamExt};
use kr_proto::rendezvous::{ClientMsg, ErrorCode, RelayAddr, RelayToken, ServerMsg};
use kr_proto::{PROTOCOL_VERSION, PeerId, WS_RENDEZVOUS_PATH};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::Instant;
use tokio_util::codec::{Framed, LengthDelimitedCodec};

use crate::NetError;
use crate::framing::control_codec;
use crate::identity::{Identity, peer_id_for_key};
use crate::transport::{self, ServerAddr, Transport};

/// Connection state of the rendezvous client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetStatus {
    /// Not connected; waiting for the next reconnect attempt.
    Offline,
    /// TCP connect / challenge-response registration in progress.
    Connecting,
    /// Registered with the server under this address.
    Online(PeerId),
}

/// Someone asked the server to connect to us (host side). Open the channel
/// with [`crate::open_host_channel`]; decide about accepting afterwards, inside
/// the encrypted session.
#[derive(Clone, PartialEq, Eq)]
pub struct IncomingOffer {
    pub from: PeerId,
    /// The viewer's key as reported by the server. Verified to hash to `from`.
    pub from_public_key: [u8; 32],
    pub token: RelayToken,
    /// Resolved and checked: never an empty TCP host or an empty WebSocket
    /// URL (those are filled in from the rendezvous server address).
    pub relay: RelayAddr,
}

/// The server brokered our `connect` request (viewer side). Open the channel
/// with [`crate::open_viewer_channel`].
#[derive(Clone, PartialEq, Eq)]
pub struct ConnectOffer {
    pub target: PeerId,
    /// The host's key as reported by the server. Verified to hash to `target`.
    pub target_public_key: [u8; 32],
    pub token: RelayToken,
    /// Resolved and checked, like [`IncomingOffer::relay`].
    pub relay: RelayAddr,
}

// Debug impls redact the relay token (it is a short-lived capability).
impl fmt::Debug for IncomingOffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("IncomingOffer")
            .field("from", &self.from)
            .field("token", &"<redacted>")
            .field("relay", &self.relay)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for ConnectOffer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectOffer")
            .field("target", &self.target)
            .field("token", &"<redacted>")
            .field("relay", &self.relay)
            .finish_non_exhaustive()
    }
}

/// Events from the rendezvous client.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum RendezvousEvent {
    /// Connection state changed (also observable via [`RendezvousHandle::status`]).
    Status(NetStatus),
    /// A viewer wants to connect to us.
    Incoming(IncomingOffer),
    /// The server reported an error, e.g. `IdConflict` or `VersionMismatch`
    /// (app too old). The client keeps retrying with back-off; surface this to
    /// the user.
    ///
    /// `IdConflict` means one of two things:
    /// * received while `Online`: another app instance with the *same* key
    ///   took over the registration;
    /// * received while registering (status never became `Online`): the ID is
    ///   bound on the server to a *different* key (first-come binding, kept
    ///   until that owner has been unseen for the server's TTL, 180 days by
    ///   default). Retrying will not help; the app should offer to generate a
    ///   new identity (= a new ID).
    ServerError { code: ErrorCode, message: String },
}

/// Timing knobs. [`Default`] gives the production values.
#[derive(Debug, Clone)]
pub struct RendezvousConfig {
    /// First reconnect delay (default 1 s); doubles after each failed attempt.
    pub backoff_min: Duration,
    /// Reconnect delay cap (default 30 s).
    pub backoff_max: Duration,
    /// Keepalive ping interval (default 15 s).
    pub ping_interval: Duration,
    /// Declare the connection dead if nothing was received for this long (default 45 s).
    pub ping_timeout: Duration,
    /// Budget for TCP connect + challenge/response registration (default 10 s).
    pub register_timeout: Duration,
    /// How long [`RendezvousHandle::connect`] waits for the server's answer (default 15 s).
    pub connect_timeout: Duration,
    /// Extra relay hosts (names or IPs, case-insensitive, any port) the client
    /// may dial when the server's offer names them (as a TCP host or as the
    /// host of a `wss://` URL). By default (empty) only an empty host (= the
    /// rendezvous server), the configured rendezvous host name, or the
    /// rendezvous server's IP are dialled, so a malicious server cannot make
    /// clients connect to arbitrary hosts. Add the server's
    /// `--public-relay-host` / `--public-url` host here if it differs.
    pub relay_allowlist: Vec<String>,
}

impl Default for RendezvousConfig {
    fn default() -> Self {
        Self {
            backoff_min: Duration::from_secs(1),
            backoff_max: Duration::from_secs(30),
            ping_interval: Duration::from_secs(15),
            ping_timeout: Duration::from_secs(45),
            register_timeout: Duration::from_secs(10),
            connect_timeout: Duration::from_secs(15),
            relay_allowlist: Vec::new(),
        }
    }
}

const EVENT_QUEUE: usize = 64;
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);

enum Command {
    Connect {
        target: PeerId,
        reply: oneshot::Sender<Result<ConnectOffer, NetError>>,
    },
    SetServer(String),
    Shutdown,
}

/// Handle to the background rendezvous client. Cheap to clone. The client
/// stops when every handle has been dropped or [`shutdown`](Self::shutdown) is called.
#[derive(Debug, Clone)]
pub struct RendezvousHandle {
    cmd: mpsc::UnboundedSender<Command>,
    status: watch::Receiver<NetStatus>,
    connect_timeout: Duration,
}

impl fmt::Debug for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Command::Connect { target, .. } => write!(f, "Connect({target})"),
            Command::SetServer(s) => write!(f, "SetServer({s})"),
            Command::Shutdown => write!(f, "Shutdown"),
        }
    }
}

impl RendezvousHandle {
    /// Ask the server to broker a session with `target`.
    ///
    /// Fails fast with [`NetError::NotConnected`] unless currently
    /// [`NetStatus::Online`]. Other errors: [`NetError::ConnectFailed`]
    /// (`PeerOffline`, `SelfConnect`, `RateLimited`, ...),
    /// [`NetError::Timeout`], [`NetError::Disconnected`], [`NetError::Protocol`]
    /// (server reported a key that does not hash to `target`).
    pub async fn connect(&self, target: PeerId) -> Result<ConnectOffer, NetError> {
        if !matches!(*self.status.borrow(), NetStatus::Online(_)) {
            return Err(NetError::NotConnected);
        }
        let (reply, rx) = oneshot::channel();
        self.cmd
            .send(Command::Connect { target, reply })
            .map_err(|_| NetError::Shutdown)?;
        match tokio::time::timeout(self.connect_timeout, rx).await {
            Err(_) => Err(NetError::Timeout(
                "waiting for the server to broker the connection",
            )),
            Ok(Err(_)) => Err(NetError::Disconnected),
            Ok(Ok(result)) => result,
        }
    }

    /// Switch to another server (`host`, `host:port` or
    /// `wss://host[:port][/base]`). Drops the current connection and
    /// reconnects immediately.
    pub fn set_server(&self, server: String) {
        let _ = self.cmd.send(Command::SetServer(server));
    }

    /// Current connection state.
    pub fn status(&self) -> NetStatus {
        *self.status.borrow()
    }

    /// A watch receiver for the connection state (alternative to the event stream).
    pub fn status_watch(&self) -> watch::Receiver<NetStatus> {
        self.status.clone()
    }

    /// Stop the client: closes the connection, status becomes `Offline`.
    pub fn shutdown(&self) {
        let _ = self.cmd.send(Command::Shutdown);
    }
}

/// Start the rendezvous client with default timings. See [`spawn_rendezvous_with`].
pub fn spawn_rendezvous(
    server: String,
    identity: Arc<Identity>,
) -> (RendezvousHandle, mpsc::Receiver<RendezvousEvent>) {
    spawn_rendezvous_with(server, identity, RendezvousConfig::default())
}

/// Start the rendezvous client: a background task that connects to `server`
/// (`host` or `host:port`, default port 47800, raw TCP; or
/// `wss://host[:port][/base]`, WebSocket over TLS to `<base>/v1/rendezvous`),
/// registers by signing the server's challenge, keeps the connection alive
/// with pings (plus WebSocket pings every 25 s) and reconnects with
/// exponential back-off (with jitter) whenever it drops.
///
/// Must be called inside a Tokio runtime. Drain the event receiver: the
/// client waits for queue space before delivering `Incoming`/`ServerError`
/// events (status events are dropped if the queue is full).
pub fn spawn_rendezvous_with(
    server: String,
    identity: Arc<Identity>,
    config: RendezvousConfig,
) -> (RendezvousHandle, mpsc::Receiver<RendezvousEvent>) {
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (status_tx, status_rx) = watch::channel(NetStatus::Offline);
    let (event_tx, event_rx) = mpsc::channel(EVENT_QUEUE);
    let handle = RendezvousHandle {
        cmd: cmd_tx,
        status: status_rx,
        connect_timeout: config.connect_timeout,
    };
    let client = Client {
        server,
        identity,
        cfg: config,
        cmd_rx,
        events: event_tx,
        status: status_tx,
        next_request_id: 1,
    };
    tokio::spawn(client.run());
    (handle, event_rx)
}

/// Parse a server address into host (no IPv6 brackets) and port: `host`,
/// `host:port`, `ip`, `ip:port`, `[v6]`, `[v6]:port` (raw TCP, port defaults
/// to [`kr_proto::DEFAULT_RENDEZVOUS_PORT`]) or `wss://host[:port][/base]` /
/// `ws://...` (port defaults to 443 / 80). Use [`ServerAddr::parse`] to keep
/// the transport and base path.
pub fn parse_server_addr(server: &str) -> Result<(String, u16), NetError> {
    let addr = ServerAddr::parse(server)?;
    Ok((addr.host().to_string(), addr.port()))
}

type ControlConn = Framed<Transport, LengthDelimitedCodec>;

struct Registered {
    framed: ControlConn,
    id: PeerId,
    /// IP of the TCP peer we connected to (the server, or its proxy), used
    /// when the server leaves a TCP relay host empty.
    server_ip: IpAddr,
    /// The rendezvous server address we dialled.
    server: ServerAddr,
}

struct PendingConnect {
    target: PeerId,
    reply: oneshot::Sender<Result<ConnectOffer, NetError>>,
}

enum SessionEnd {
    Shutdown,
    ServerChanged,
    Lost(NetError),
}

struct Client {
    server: String,
    identity: Arc<Identity>,
    cfg: RendezvousConfig,
    cmd_rx: mpsc::UnboundedReceiver<Command>,
    events: mpsc::Sender<RendezvousEvent>,
    status: watch::Sender<NetStatus>,
    next_request_id: u32,
}

impl Client {
    async fn run(mut self) {
        let mut backoff = self.cfg.backoff_min;
        loop {
            self.set_status(NetStatus::Connecting);
            let attempt = connect_and_register(
                self.server.clone(),
                self.identity.clone(),
                self.cfg.register_timeout,
            );
            tokio::pin!(attempt);
            let result = loop {
                tokio::select! {
                    r = &mut attempt => break Some(r),
                    cmd = self.cmd_rx.recv() => match cmd {
                        None | Some(Command::Shutdown) => return self.stop(),
                        Some(Command::SetServer(s)) => { self.server = s; break None; }
                        Some(Command::Connect { reply, .. }) => { let _ = reply.send(Err(NetError::NotConnected)); }
                    },
                }
            };
            let Some(result) = result else {
                backoff = self.cfg.backoff_min;
                continue;
            };

            match result {
                Ok(conn) => {
                    backoff = self.cfg.backoff_min;
                    tracing::info!(server = %self.server, id = %conn.id, "registered with rendezvous server");
                    self.set_status(NetStatus::Online(conn.id));
                    match self.run_session(conn).await {
                        SessionEnd::Shutdown => return self.stop(),
                        SessionEnd::ServerChanged => {
                            self.set_status(NetStatus::Offline);
                            continue;
                        }
                        SessionEnd::Lost(e) => {
                            tracing::warn!(error = %e, "rendezvous connection lost");
                            // Another instance with the same identity took over our ID:
                            // retry slowly instead of fighting it every second.
                            if matches!(
                                e,
                                NetError::Server {
                                    code: ErrorCode::IdConflict,
                                    ..
                                }
                            ) {
                                backoff = self.cfg.backoff_max;
                            }
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!(server = %self.server, error = %e, "rendezvous connect failed");
                    if let NetError::Server { code, message } = e {
                        self.emit(RendezvousEvent::ServerError { code, message })
                            .await;
                    }
                }
            }
            self.set_status(NetStatus::Offline);

            // Back-off wait, still answering commands.
            let sleep = tokio::time::sleep(jitter(backoff));
            tokio::pin!(sleep);
            let mut immediate = false;
            loop {
                tokio::select! {
                    _ = &mut sleep => break,
                    cmd = self.cmd_rx.recv() => match cmd {
                        None | Some(Command::Shutdown) => return self.stop(),
                        Some(Command::SetServer(s)) => { self.server = s; immediate = true; break; }
                        Some(Command::Connect { reply, .. }) => { let _ = reply.send(Err(NetError::NotConnected)); }
                    },
                }
            }
            backoff = if immediate {
                self.cfg.backoff_min
            } else {
                (backoff * 2).min(self.cfg.backoff_max)
            };
        }
    }

    fn stop(&mut self) {
        self.set_status(NetStatus::Offline);
        tracing::debug!("rendezvous client stopped");
    }

    fn set_status(&mut self, status: NetStatus) {
        let changed = self.status.send_if_modified(|s| {
            if *s == status {
                false
            } else {
                *s = status;
                true
            }
        });
        if changed
            && self
                .events
                .try_send(RendezvousEvent::Status(status))
                .is_err()
        {
            tracing::debug!("event queue full or closed; status event dropped");
        }
    }

    async fn emit(&self, event: RendezvousEvent) {
        // Ignore a dropped receiver: the app may only use the handle.
        let _ = self.events.send(event).await;
    }

    fn alloc_request_id(&mut self, pending: &HashMap<u32, PendingConnect>) -> u32 {
        loop {
            let id = self.next_request_id;
            self.next_request_id = self.next_request_id.wrapping_add(1);
            if !pending.contains_key(&id) {
                return id;
            }
        }
    }

    async fn run_session(&mut self, mut conn: Registered) -> SessionEnd {
        let mut pending: HashMap<u32, PendingConnect> = HashMap::new();
        let mut ping = tokio::time::interval_at(
            Instant::now() + self.cfg.ping_interval,
            self.cfg.ping_interval,
        );
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut last_rx = Instant::now();
        let mut nonce: u64 = getrandom::u64().unwrap_or(0);

        let end = loop {
            tokio::select! {
                frame = conn.framed.next() => match frame {
                    None => break SessionEnd::Lost(NetError::Disconnected),
                    Some(Err(e)) => break SessionEnd::Lost(NetError::Io(e)),
                    Some(Ok(bytes)) => {
                        last_rx = Instant::now();
                        match kr_proto::decode::<ServerMsg>(&bytes) {
                            Ok(msg) => {
                                if let Err(e) = self.handle_server_msg(&mut conn, &mut pending, msg).await {
                                    break SessionEnd::Lost(e);
                                }
                            }
                            // Possibly a message added in a newer server version.
                            Err(e) => tracing::warn!(error = %e, "ignoring undecodable server message"),
                        }
                    }
                },
                cmd = self.cmd_rx.recv() => match cmd {
                    None | Some(Command::Shutdown) => break SessionEnd::Shutdown,
                    Some(Command::SetServer(s)) => {
                        self.server = s;
                        break SessionEnd::ServerChanged;
                    }
                    Some(Command::Connect { target, reply }) => {
                        pending.retain(|_, p| !p.reply.is_closed());
                        let request_id = self.alloc_request_id(&pending);
                        if let Err(e) = send_client_msg(&mut conn.framed, &ClientMsg::Connect { request_id, target }).await {
                            let _ = reply.send(Err(NetError::Disconnected));
                            break SessionEnd::Lost(e);
                        }
                        pending.insert(request_id, PendingConnect { target, reply });
                    }
                },
                _ = ping.tick() => {
                    if last_rx.elapsed() > self.cfg.ping_timeout {
                        break SessionEnd::Lost(NetError::Timeout("rendezvous keepalive"));
                    }
                    nonce = nonce.wrapping_add(1);
                    if let Err(e) = send_client_msg(&mut conn.framed, &ClientMsg::Ping { nonce }).await {
                        break SessionEnd::Lost(e);
                    }
                }
            }
        };
        for (_, p) in pending.drain() {
            let _ = p.reply.send(Err(NetError::Disconnected));
        }
        end
    }

    async fn handle_server_msg(
        &mut self,
        conn: &mut Registered,
        pending: &mut HashMap<u32, PendingConnect>,
        msg: ServerMsg,
    ) -> Result<(), NetError> {
        match msg {
            ServerMsg::Ping { nonce } => {
                send_client_msg(&mut conn.framed, &ClientMsg::Pong { nonce }).await?
            }
            ServerMsg::Pong { .. } => {}
            ServerMsg::Incoming {
                from,
                from_public_key,
                token,
                relay,
            } => {
                if peer_id_for_key(&from_public_key) != from {
                    tracing::warn!(%from, "ignoring Incoming whose key does not match the sender's ID");
                    return Ok(());
                }
                let relay = match resolve_relay(
                    relay,
                    &conn.server,
                    conn.server_ip,
                    &self.cfg.relay_allowlist,
                ) {
                    Ok(relay) => relay,
                    Err(e) => {
                        tracing::warn!(%from, error = %e, "ignoring Incoming with a disallowed relay");
                        return Ok(());
                    }
                };
                tracing::info!(%from, "incoming connection request");
                self.emit(RendezvousEvent::Incoming(IncomingOffer {
                    from,
                    from_public_key,
                    token,
                    relay,
                }))
                .await;
            }
            ServerMsg::ConnectReady {
                request_id,
                target_public_key,
                token,
                relay,
            } => {
                let Some(p) = pending.remove(&request_id) else {
                    tracing::debug!(request_id, "ConnectReady for unknown/expired request");
                    return Ok(());
                };
                let result = if peer_id_for_key(&target_public_key) != p.target {
                    tracing::warn!(target = %p.target, "server reported a key that does not match the target ID");
                    Err(NetError::Protocol(
                        "server reported a key that does not match the target ID".into(),
                    ))
                } else {
                    resolve_relay(
                        relay,
                        &conn.server,
                        conn.server_ip,
                        &self.cfg.relay_allowlist,
                    )
                    .map(|relay| ConnectOffer {
                        target: p.target,
                        target_public_key,
                        token,
                        relay,
                    })
                };
                if let Err(e @ NetError::RelayNotAllowed(_)) = &result {
                    tracing::warn!(target = %p.target, error = %e, "server offered a disallowed relay");
                }
                let _ = p.reply.send(result);
            }
            ServerMsg::ConnectFailed { request_id, reason } => {
                if let Some(p) = pending.remove(&request_id) {
                    let _ = p.reply.send(Err(NetError::ConnectFailed(reason)));
                }
            }
            ServerMsg::Error { code, message } => {
                tracing::warn!(?code, %message, "server error");
                self.emit(RendezvousEvent::ServerError {
                    code,
                    message: message.clone(),
                })
                .await;
                if matches!(
                    code,
                    ErrorCode::NotRegistered
                        | ErrorCode::IdConflict
                        | ErrorCode::VersionMismatch
                        | ErrorCode::BadSignature
                ) {
                    return Err(NetError::Server { code, message });
                }
            }
            ServerMsg::Hello { .. } | ServerMsg::Registered { .. } => {
                tracing::debug!("ignoring unexpected handshake message after registration");
            }
        }
        Ok(())
    }
}

/// Fill in an empty relay address from the rendezvous server address and
/// refuse relays outside the allowed set (SSRF guard, see
/// [`relay_host_allowed`]). No TLS downgrade: a client that reached the
/// rendezvous over `wss://` only dials `wss://` relays.
fn resolve_relay(
    relay: RelayAddr,
    server: &ServerAddr,
    server_ip: IpAddr,
    allowlist: &[String],
) -> Result<RelayAddr, NetError> {
    match relay {
        RelayAddr::Tcp { host, port } => {
            if port == 0 {
                return Err(NetError::RelayNotAllowed(format!("{host}:0")));
            }
            if server.is_tls() {
                return Err(NetError::RelayNotAllowed(format!(
                    "{}: plain TCP relay offered over a TLS rendezvous",
                    RelayAddr::tcp(host, port)
                )));
            }
            if host.trim().is_empty() {
                return Ok(RelayAddr::tcp(server_ip.to_string(), port));
            }
            if relay_host_allowed(&host, server.host(), server_ip, allowlist) {
                Ok(RelayAddr::Tcp { host, port })
            } else {
                Err(NetError::RelayNotAllowed(host))
            }
        }
        RelayAddr::WebSocket { url } if url.trim().is_empty() => match server.relay_url() {
            Some(url) => Ok(RelayAddr::WebSocket { url }),
            None => Err(NetError::RelayNotAllowed(
                "empty WebSocket relay URL from a TCP rendezvous server".into(),
            )),
        },
        RelayAddr::WebSocket { url } => {
            let relay = match ServerAddr::parse(&url) {
                Ok(relay @ ServerAddr::WebSocket { .. }) => relay,
                _ => return Err(NetError::RelayNotAllowed(url)),
            };
            if server.is_tls() && !relay.is_tls() {
                return Err(NetError::RelayNotAllowed(format!(
                    "{url}: plain WebSocket relay offered over a TLS rendezvous"
                )));
            }
            if !relay_host_allowed(relay.host(), server.host(), server_ip, allowlist) {
                return Err(NetError::RelayNotAllowed(url));
            }
            Ok(RelayAddr::WebSocket {
                url: relay.ws_url("").unwrap_or(url),
            })
        }
    }
}

/// Whether a relay named by the server may be dialled. `relay_host` is a TCP
/// host or a `ws://` / `wss://` relay URL (its host is checked). Allowed: an
/// empty host, the rendezvous host we dialled (`server_host`), the IP we
/// reached the rendezvous server at (`server_ip`), or an entry of `allowlist`
/// (all case-insensitive; IPv6 brackets ignored; ports and URL paths are not
/// restricted). An unparsable URL is refused.
pub fn relay_host_allowed(
    relay_host: &str,
    server_host: &str,
    server_ip: IpAddr,
    allowlist: &[String],
) -> bool {
    let norm = |h: &str| {
        h.trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .to_ascii_lowercase()
    };
    let host = if relay_host.contains("://") {
        match ServerAddr::parse(relay_host) {
            Ok(url @ ServerAddr::WebSocket { .. }) => norm(url.host()),
            _ => return false,
        }
    } else {
        norm(relay_host)
    };
    if host.is_empty() || host == norm(server_host) {
        return true;
    }
    if host.parse::<IpAddr>().is_ok_and(|ip| ip == server_ip) {
        return true;
    }
    allowlist
        .iter()
        .any(|a| !a.trim().is_empty() && norm(a) == host)
}

/// Multiply by a random factor in [0.8, 1.2) so clients don't reconnect in lock-step.
fn jitter(d: Duration) -> Duration {
    let r = getrandom::u32().unwrap_or(u32::MAX / 2);
    let factor = 0.8 + 0.4 * (f64::from(r) / f64::from(u32::MAX));
    d.mul_f64(factor)
}

async fn send_client_msg(framed: &mut ControlConn, msg: &ClientMsg) -> Result<(), NetError> {
    let bytes = kr_proto::encode(msg)?;
    tokio::time::timeout(WRITE_TIMEOUT, framed.send(Bytes::from(bytes)))
        .await
        .map_err(|_| NetError::Timeout("writing to the rendezvous server"))??;
    Ok(())
}

async fn recv_server_msg(framed: &mut ControlConn) -> Result<ServerMsg, NetError> {
    match framed.next().await {
        None => Err(NetError::Disconnected),
        Some(Err(e)) => Err(NetError::Io(e)),
        Some(Ok(bytes)) => Ok(kr_proto::decode(&bytes)?),
    }
}

async fn connect_and_register(
    server: String,
    identity: Arc<Identity>,
    budget: Duration,
) -> Result<Registered, NetError> {
    tokio::time::timeout(budget, async move {
        let addr = ServerAddr::parse(&server)?;
        let (stream, server_ip) = transport::dial(&addr, WS_RENDEZVOUS_PATH).await?;
        let mut framed = Framed::new(stream, control_codec());

        let challenge = match recv_server_msg(&mut framed).await? {
            ServerMsg::Hello { version, challenge } => {
                if version != PROTOCOL_VERSION {
                    tracing::warn!(
                        server_version = version,
                        ours = PROTOCOL_VERSION,
                        "protocol version differs"
                    );
                }
                challenge
            }
            ServerMsg::Error { code, message } => return Err(NetError::Server { code, message }),
            _ => return Err(NetError::Protocol("expected Hello from the server".into())),
        };
        let register = ClientMsg::Register {
            version: PROTOCOL_VERSION,
            public_key: identity.public_key(),
            signature: identity.sign_register_challenge(&challenge).to_vec(),
        };
        send_client_msg(&mut framed, &register).await?;
        match recv_server_msg(&mut framed).await? {
            ServerMsg::Registered { id } if id == identity.peer_id() => Ok(Registered {
                framed,
                id,
                server_ip,
                server: addr,
            }),
            ServerMsg::Registered { id } => Err(NetError::Protocol(format!(
                "server registered us as {id}, expected {}",
                identity.peer_id()
            ))),
            ServerMsg::Error { code, message } => Err(NetError::Server { code, message }),
            _ => Err(NetError::Protocol(
                "expected Registered from the server".into(),
            )),
        }
    })
    .await
    .map_err(|_| NetError::Timeout("registering with the rendezvous server"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_addr_parsing() {
        let p = |s: &str| parse_server_addr(s).ok();
        assert_eq!(p("example.com"), Some(("example.com".into(), 47800)));
        assert_eq!(p(" example.com:9000 "), Some(("example.com".into(), 9000)));
        assert_eq!(p("10.0.0.1"), Some(("10.0.0.1".into(), 47800)));
        assert_eq!(p("10.0.0.1:1234"), Some(("10.0.0.1".into(), 1234)));
        assert_eq!(p("::1"), Some(("::1".into(), 47800)));
        assert_eq!(p("[::1]"), Some(("::1".into(), 47800)));
        assert_eq!(p("[::1]:5000"), Some(("::1".into(), 5000)));
        assert_eq!(p(""), None);
        assert_eq!(p("host:notaport"), None);
        assert_eq!(p("host:0"), None);
        assert_eq!(p(":80"), None);
        // WebSocket URLs: host and port (default 443 / 80).
        assert_eq!(
            p("wss://Remote.Example.org"),
            Some(("remote.example.org".into(), 443))
        );
        assert_eq!(p("ws://10.0.0.1/kr"), Some(("10.0.0.1".into(), 80)));
        assert_eq!(p("wss://[::1]:8443"), Some(("::1".into(), 8443)));
        assert_eq!(p("https://example.com"), None);
    }

    #[test]
    fn relay_host_allowlist() {
        let ip: IpAddr = "203.0.113.7".parse().unwrap();
        let none: Vec<String> = Vec::new();
        assert!(relay_host_allowed("", "rdv.example.org", ip, &none));
        assert!(relay_host_allowed(
            "RDV.example.org",
            "rdv.example.org",
            ip,
            &none
        ));
        assert!(relay_host_allowed(
            "203.0.113.7",
            "rdv.example.org",
            ip,
            &none
        ));
        assert!(!relay_host_allowed(
            "relay.example.org",
            "rdv.example.org",
            ip,
            &none
        ));
        assert!(!relay_host_allowed(
            "127.0.0.1",
            "rdv.example.org",
            ip,
            &none
        ));
        assert!(!relay_host_allowed(
            "169.254.169.254",
            "rdv.example.org",
            ip,
            &none
        ));
        let allow = vec![
            "Relay.Example.org".to_string(),
            "[2001:db8::1]".to_string(),
            " ".to_string(),
        ];
        assert!(relay_host_allowed(
            "relay.example.org",
            "rdv.example.org",
            ip,
            &allow
        ));
        assert!(relay_host_allowed(
            "2001:db8::1",
            "rdv.example.org",
            ip,
            &allow
        ));
        assert!(!relay_host_allowed(
            "evil.example.org",
            "rdv.example.org",
            ip,
            &allow
        ));
        let v6: IpAddr = "2001:db8::5".parse().unwrap();
        assert!(relay_host_allowed("[2001:db8::5]", "rdv", v6, &none));
    }

    #[test]
    fn relay_url_allowlist() {
        let ip: IpAddr = "203.0.113.7".parse().unwrap();
        let none: Vec<String> = Vec::new();
        let server = "remote.example.org";
        assert!(relay_host_allowed(
            "wss://Remote.Example.org/v1/relay",
            server,
            ip,
            &none
        ));
        assert!(relay_host_allowed(
            "wss://remote.example.org:8443/x/v1/relay",
            server,
            ip,
            &none
        ));
        assert!(relay_host_allowed(
            "ws://203.0.113.7:8080",
            server,
            ip,
            &none
        ));
        assert!(!relay_host_allowed(
            "wss://evil.example.org/v1/relay",
            server,
            ip,
            &none
        ));
        // The host part is what counts, not a look-alike in the path or user info.
        assert!(!relay_host_allowed(
            "wss://evil.example.org/remote.example.org",
            server,
            ip,
            &none
        ));
        assert!(!relay_host_allowed(
            "wss://remote.example.org@evil.example.org/",
            server,
            ip,
            &none
        ));
        assert!(!relay_host_allowed(
            "https://remote.example.org/",
            server,
            ip,
            &none
        ));
        let allow = vec!["relay.example.org".to_string()];
        assert!(relay_host_allowed(
            "wss://relay.example.org/v1/relay",
            server,
            ip,
            &allow
        ));
    }

    #[test]
    fn relay_resolution_per_transport() {
        let ip: IpAddr = "203.0.113.7".parse().unwrap();
        let none: Vec<String> = Vec::new();
        let tcp = ServerAddr::parse("rdv.example.org:47800").unwrap();
        let wss = ServerAddr::parse("wss://Rdv.Example.org/base/").unwrap();
        let ws = ServerAddr::parse("ws://127.0.0.1:8080").unwrap();
        let resolve =
            |relay: RelayAddr, server: &ServerAddr| resolve_relay(relay, server, ip, &none);

        // TCP rendezvous: empty host = the server's IP (unchanged behaviour).
        assert_eq!(
            resolve(RelayAddr::tcp("", 47801), &tcp).unwrap(),
            RelayAddr::tcp("203.0.113.7", 47801)
        );
        assert!(matches!(
            resolve(RelayAddr::tcp("x", 0), &tcp),
            Err(NetError::RelayNotAllowed(_))
        ));
        // An empty WebSocket URL means "same server, same transport".
        assert_eq!(
            resolve(RelayAddr::websocket(""), &wss).unwrap(),
            RelayAddr::websocket("wss://rdv.example.org/base/v1/relay")
        );
        assert_eq!(
            resolve(RelayAddr::websocket(""), &ws).unwrap(),
            RelayAddr::websocket("ws://127.0.0.1:8080/v1/relay")
        );
        assert!(matches!(
            resolve(RelayAddr::websocket(""), &tcp),
            Err(NetError::RelayNotAllowed(_))
        ));
        // Explicit URLs: same host allowed, foreign host refused, canonicalised.
        assert_eq!(
            resolve(
                RelayAddr::websocket("wss://RDV.example.org:443/v1/relay/"),
                &wss
            )
            .unwrap(),
            RelayAddr::websocket("wss://rdv.example.org/v1/relay")
        );
        assert!(matches!(
            resolve(
                RelayAddr::websocket("wss://evil.example.org/v1/relay"),
                &wss
            ),
            Err(NetError::RelayNotAllowed(_))
        ));
        assert!(matches!(
            resolve(RelayAddr::websocket("not a url"), &wss),
            Err(NetError::RelayNotAllowed(_))
        ));
        assert!(matches!(
            resolve(RelayAddr::websocket("rdv.example.org:47801"), &tcp),
            Err(NetError::RelayNotAllowed(_))
        ));
        // A TCP rendezvous client may follow a wss relay on an allowed host.
        assert_eq!(
            resolve(RelayAddr::websocket("wss://rdv.example.org/v1/relay"), &tcp).unwrap(),
            RelayAddr::websocket("wss://rdv.example.org/v1/relay")
        );
        // No TLS downgrade for a wss rendezvous client.
        assert!(matches!(
            resolve(RelayAddr::websocket("ws://rdv.example.org/v1/relay"), &wss),
            Err(NetError::RelayNotAllowed(_))
        ));
        assert!(matches!(
            resolve(RelayAddr::tcp("", 47801), &wss),
            Err(NetError::RelayNotAllowed(_))
        ));
        assert!(matches!(
            resolve(RelayAddr::tcp("rdv.example.org", 47801), &wss),
            Err(NetError::RelayNotAllowed(_))
        ));
        // A plain ws:// rendezvous may use plain relays on its own host.
        assert_eq!(
            resolve(RelayAddr::tcp("", 47801), &ws).unwrap(),
            RelayAddr::tcp("203.0.113.7", 47801)
        );
    }

    #[test]
    fn jitter_stays_in_range() {
        for _ in 0..100 {
            let d = jitter(Duration::from_secs(10));
            assert!(d >= Duration::from_secs(8) && d < Duration::from_secs(12));
        }
    }

    #[test]
    fn offers_redact_token_in_debug() {
        let offer = ConnectOffer {
            target: PeerId::new(123_456_789).unwrap(),
            target_public_key: [0; 32],
            token: [0xAB; 16],
            relay: RelayAddr::tcp("h", 1),
        };
        let s = format!("{offer:?}");
        assert!(s.contains("redacted") && !s.contains("171"));
    }
}
