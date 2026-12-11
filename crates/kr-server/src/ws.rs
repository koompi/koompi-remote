//! WebSocket listener: one plain-HTTP port for both services, routed by path,
//! meant to sit behind an HTTPS proxy that terminates TLS.
//!
//! * `GET /v1/rendezvous` (WebSocket upgrade) — the rendezvous control channel;
//! * `GET /v1/relay` (WebSocket upgrade) — the relay;
//! * `GET` / `HEAD /health` — `200 ok`;
//! * anything else — `404`. A WebSocket path without a valid upgrade gets
//!   `426` (`400` for a malformed key).
//!
//! After the upgrade the connection is a byte stream ([`WsStream`]) carrying
//! exactly what the TCP listeners carry, and is served by the same code.
//!
//! Abuse limits: the request head is capped at 8 KiB and must arrive within
//! `handshake_timeout`. Connections from untrusted peers are admitted by
//! their own IP at accept time, like TCP. Connections from a trusted proxy
//! (`trusted_proxies`) are admitted after the head is read, by the client IP
//! from `X-Forwarded-For` (see [`crate::proxy::client_ip`]); until then they
//! hold one of [`MAX_PENDING_PROXY_HANDSHAKES`] handshake slots.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use kr_net::WsStream;
use kr_net::transport::ws_config;
use kr_proto::{WS_HEALTH_PATH, WS_RELAY_PATH, WS_RENDEZVOUS_PATH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::OwnedSemaphorePermit;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::Role;
use tracing::Instrument;

use crate::proxy::{client_ip, is_trusted};
use crate::{ClientTransport, ConnGuard, Shared};

/// Max size of the HTTP request head (request line + headers).
pub const MAX_REQUEST_HEAD: usize = 8 * 1024;
/// Max headers in the request head.
const MAX_HEADERS: usize = 32;
/// Connections from trusted proxies that may be in the HTTP handshake at
/// once (they cannot be limited per client IP before the head is read).
pub const MAX_PENDING_PROXY_HANDSHAKES: usize = 1024;

/// How a WebSocket-listener connection was let in.
pub(crate) enum Admission {
    /// Untrusted peer: admitted by its own IP at accept time.
    Admitted(ConnGuard),
    /// Trusted proxy: admission by the forwarded client IP is still to come.
    Pending(OwnedSemaphorePermit),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Service {
    Rendezvous,
    Relay,
}

pub(crate) async fn handle(
    shared: Arc<Shared>,
    stream: TcpStream,
    peer: SocketAddr,
    admission: Admission,
) {
    let span = tracing::info_span!("ws", %peer, client = tracing::field::Empty);
    serve(shared, stream, peer, admission)
        .instrument(span)
        .await
}

async fn serve(shared: Arc<Shared>, mut stream: TcpStream, peer: SocketAddr, admission: Admission) {
    let _ = stream.set_nodelay(true);
    let handshake = tokio::time::timeout(
        shared.cfg.handshake_timeout,
        http_handshake(&shared, &mut stream, peer, admission),
    )
    .await;
    let (service, client, guard, leftover) = match handshake {
        Ok(Some(upgraded)) => upgraded,
        Ok(None) => return,
        Err(_) => {
            tracing::debug!("HTTP handshake timed out");
            return;
        }
    };
    let ws =
        WebSocketStream::from_partially_read(stream, leftover, Role::Server, Some(ws_config()))
            .await;
    let io = WsStream::new(ws, Some(shared.cfg.ws_ping_interval));
    match service {
        Service::Rendezvous => {
            crate::rendezvous::handle(shared, io, client, guard, ClientTransport::WebSocket).await
        }
        Service::Relay => crate::relay::handle(shared, Box::new(io), client, guard).await,
    }
}

/// Read and answer the HTTP request. Returns the service, the client
/// address, its connection slot and any bytes read past the request head, if
/// the connection was upgraded.
async fn http_handshake(
    shared: &Arc<Shared>,
    stream: &mut TcpStream,
    peer: SocketAddr,
    admission: Admission,
) -> Option<(Service, SocketAddr, ConnGuard, Vec<u8>)> {
    let (buf, head_len) = match read_head(stream).await {
        Ok(Some(head)) => head,
        Ok(None) => return None,
        Err(HeadError::TooLarge) => {
            respond(stream, 431, "Request Header Fields Too Large", "", false).await;
            return None;
        }
        Err(HeadError::Io(e)) => {
            tracing::debug!(error = %e, "reading HTTP request failed");
            return None;
        }
    };
    let mut headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut req = httparse::Request::new(&mut headers);
    match req.parse(&buf[..head_len]) {
        Ok(httparse::Status::Complete(_)) => {}
        Ok(httparse::Status::Partial) | Err(_) => {
            respond(stream, 400, "Bad Request", "", false).await;
            return None;
        }
    }
    let method = req.method.unwrap_or("");
    let path = req.path.unwrap_or("").split('?').next().unwrap_or("");
    let service = match (method, path) {
        ("GET" | "HEAD", WS_HEALTH_PATH) => {
            respond(stream, 200, "OK", "ok", method == "HEAD").await;
            return None;
        }
        ("GET", WS_RENDEZVOUS_PATH) => Service::Rendezvous,
        ("GET", WS_RELAY_PATH) => Service::Relay,
        _ => {
            tracing::debug!(method, path, "no such route");
            respond(stream, 404, "Not Found", "not found\n", method == "HEAD").await;
            return None;
        }
    };
    let key = match check_upgrade(&req) {
        Ok(key) => key,
        Err((status, reason)) => {
            respond(
                stream,
                status,
                reason,
                "WebSocket upgrade required\n",
                false,
            )
            .await;
            return None;
        }
    };

    // The real client: X-Forwarded-For counts only from a trusted proxy.
    let trusted = &shared.cfg.trusted_proxies;
    let forwarded: Vec<&str> = req
        .headers
        .iter()
        .filter(|h| h.name.eq_ignore_ascii_case("x-forwarded-for"))
        .filter_map(|h| std::str::from_utf8(h.value).ok())
        .collect();
    let ip = client_ip(peer.ip(), &forwarded, trusted);
    let via_proxy = is_trusted(peer.ip(), trusted);
    let client = SocketAddr::new(ip, if via_proxy { 0 } else { peer.port() });
    tracing::Span::current().record("client", tracing::field::display(ip));

    let guard = match admission {
        Admission::Admitted(guard) => guard,
        Admission::Pending(_permit) => match shared.admit(ip) {
            Some(guard) => guard,
            None => {
                tracing::debug!(%ip, "WebSocket connection rejected (connection limits)");
                respond(stream, 503, "Service Unavailable", "busy\n", false).await;
                return None;
            }
        },
    };

    let accept = derive_accept_key(key.as_bytes());
    let response = format!(
        "HTTP/1.1 101 Switching Protocols\r\n\
         Upgrade: websocket\r\n\
         Connection: Upgrade\r\n\
         Sec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    if let Err(e) = write_all_flush(stream, response.as_bytes()).await {
        tracing::debug!(error = %e, "writing the upgrade response failed");
        return None;
    }
    tracing::debug!(?service, "WebSocket upgraded");
    let leftover = buf[head_len..].to_vec();
    Some((service, client, guard, leftover))
}

/// RFC 6455 opening-handshake checks; returns the `Sec-WebSocket-Key`.
fn check_upgrade<'a>(req: &httparse::Request<'_, 'a>) -> Result<&'a str, (u16, &'static str)> {
    let header = |name: &str| {
        req.headers
            .iter()
            .filter(|h| h.name.eq_ignore_ascii_case(name))
            .filter_map(|h| std::str::from_utf8(h.value).ok())
            .collect::<Vec<&'a str>>()
    };
    let has_token = |name: &str, token: &str| {
        header(name)
            .iter()
            .flat_map(|v| v.split(','))
            .any(|t| t.trim().eq_ignore_ascii_case(token))
    };
    if req.version != Some(1)
        || !has_token("upgrade", "websocket")
        || !has_token("connection", "upgrade")
    {
        return Err((426, "Upgrade Required"));
    }
    if !header("sec-websocket-version")
        .iter()
        .any(|v| v.trim() == "13")
    {
        return Err((426, "Upgrade Required"));
    }
    match header("sec-websocket-key").as_slice() {
        [key] if key.trim().len() == 24 => Ok(key.trim()),
        _ => Err((400, "Bad Request")),
    }
}

enum HeadError {
    TooLarge,
    Io(std::io::Error),
}

/// Read until the end of the request head (`\r\n\r\n`). Returns the bytes
/// read (possibly including the start of WebSocket data) and the head length,
/// or `None` on EOF before a complete head.
async fn read_head(stream: &mut TcpStream) -> Result<Option<(Vec<u8>, usize)>, HeadError> {
    let mut buf = Vec::with_capacity(1024);
    let mut chunk = [0u8; 2048];
    loop {
        if buf.len() >= MAX_REQUEST_HEAD {
            return Err(HeadError::TooLarge);
        }
        let want = chunk.len().min(MAX_REQUEST_HEAD - buf.len());
        let n = stream
            .read(&mut chunk[..want])
            .await
            .map_err(HeadError::Io)?;
        if n == 0 {
            return Ok(None);
        }
        let search_from = buf.len().saturating_sub(3);
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf[search_from..].windows(4).position(|w| w == b"\r\n\r\n") {
            return Ok(Some((buf, search_from + pos + 4)));
        }
    }
}

/// Send a small plain-text response and close.
async fn respond(stream: &mut TcpStream, status: u16, reason: &str, body: &str, head_only: bool) {
    let extra = if status == 426 {
        "Upgrade: websocket\r\nSec-WebSocket-Version: 13\r\n"
    } else {
        ""
    };
    let mut response = format!(
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\
         Content-Length: {}\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\
         {extra}\r\n",
        body.len()
    );
    if !head_only {
        response.push_str(body);
    }
    if write_all_flush(stream, response.as_bytes()).await.is_ok() {
        let _ = stream.shutdown().await;
    }
}

async fn write_all_flush(stream: &mut TcpStream, bytes: &[u8]) -> std::io::Result<()> {
    stream.write_all(bytes).await?;
    stream.flush().await
}

/// The IP a WebSocket-listener connection is limited by before its request
/// head is read: `None` for a trusted proxy (decided later).
pub(crate) fn early_admission_ip(shared: &Shared, peer: IpAddr) -> Option<IpAddr> {
    (!is_trusted(peer, &shared.cfg.trusted_proxies)).then_some(peer)
}
