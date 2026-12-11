//! Transports to the KOOMPI Remote server: raw TCP, or WebSocket (`ws://`, or
//! `wss://` with TLS via rustls and the Mozilla/webpki root store; no OpenSSL).
//!
//! Every transport is used as a plain **byte stream**: the rendezvous control
//! frames (u32 length + postcard) and the relay bytes (RelayHello + Noise)
//! are exactly the same on TCP and WebSocket. [`WsStream`] adapts a
//! WebSocket to `AsyncRead` / `AsyncWrite` (bytes travel in binary messages,
//! message boundaries carry no meaning), so the Noise channel and the framing
//! code stay transport-agnostic. TLS is an *extra* layer between the client
//! and the HTTPS proxy; the session itself is always end-to-end encrypted by
//! Noise, whatever the transport.
//!
//! Server address forms (see [`ServerAddr::parse`]):
//! * `host`, `host:port`, `ip`, `ip:port`, `[v6]`, `[v6]:port` — raw TCP (default port 47800);
//! * `wss://host[:port][/base]` — WebSocket over TLS (default port 443);
//! * `ws://host[:port][/base]` — plain WebSocket (default port 80), for LAN / tests.
//!
//! The rendezvous channel lives at `<base>/v1/rendezvous`, the relay at
//! `<base>/v1/relay` (unless the server names another relay URL).

use std::fmt;
use std::future::Future;
use std::io;
use std::net::{IpAddr, Ipv6Addr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll, ready};
use std::time::Duration;

use bytes::Bytes;
use futures::{Sink, Stream};
use kr_proto::{DEFAULT_RENDEZVOUS_PORT, WS_RELAY_PATH, WS_RENDEZVOUS_PATH};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::client::TlsStream;
use tokio_rustls::rustls;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{self, Message};

use crate::NetError;

/// WebSocket ping interval, client and server side. The KOOMPI Cloud proxy
/// drops a connection after 150 s without traffic; 25 s keeps well clear of
/// that and of typical 60 s proxy defaults.
pub const WS_PING_INTERVAL: Duration = Duration::from_secs(25);
/// Max WebSocket message / frame accepted (both ends). Writers never send
/// more than [`WS_WRITE_CHUNK`] per message, so this is generous.
pub const WS_MAX_MESSAGE_LEN: usize = 256 * 1024;
/// Max bytes [`WsStream`] puts into one binary message.
pub const WS_WRITE_CHUNK: usize = 64 * 1024;
/// Default port of `wss://` URLs.
pub const WSS_DEFAULT_PORT: u16 = 443;
/// Default port of `ws://` URLs.
pub const WS_DEFAULT_PORT: u16 = 80;
const MAX_URL_PATH_LEN: usize = 256;

/// WebSocket limits shared by the client and `kr-server`.
pub fn ws_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .max_message_size(Some(WS_MAX_MESSAGE_LEN))
        .max_frame_size(Some(WS_MAX_MESSAGE_LEN))
}

// ---------------------------------------------------------------------------
// Addresses
// ---------------------------------------------------------------------------

/// A parsed server address: raw TCP or a WebSocket base URL.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ServerAddr {
    /// Raw TCP. `host` has no IPv6 brackets.
    Tcp { host: String, port: u16 },
    /// WebSocket base URL. `host` is lower-case without IPv6 brackets; `path`
    /// is the base path (`""` or `/base`, no trailing slash).
    WebSocket {
        tls: bool,
        host: String,
        port: u16,
        path: String,
    },
}

impl ServerAddr {
    /// Parse `host[:port]` (raw TCP, default port 47800) or
    /// `wss://host[:port][/base]` / `ws://host[:port][/base]`. URLs with user
    /// info, a query or a fragment are rejected, as is any other scheme.
    pub fn parse(server: &str) -> Result<Self, NetError> {
        let s = server.trim();
        let invalid = || NetError::InvalidAddress(server.to_string());
        if let Some((scheme, rest)) = s.split_once("://") {
            let tls = if scheme.eq_ignore_ascii_case("wss") {
                true
            } else if scheme.eq_ignore_ascii_case("ws") {
                false
            } else {
                return Err(invalid());
            };
            return parse_ws(tls, rest).ok_or_else(invalid);
        }
        let (host, port) = parse_tcp(s).ok_or_else(invalid)?;
        Ok(ServerAddr::Tcp { host, port })
    }

    /// Host name or IP (no brackets).
    pub fn host(&self) -> &str {
        match self {
            ServerAddr::Tcp { host, .. } | ServerAddr::WebSocket { host, .. } => host,
        }
    }

    /// TCP port to dial.
    pub fn port(&self) -> u16 {
        match self {
            ServerAddr::Tcp { port, .. } | ServerAddr::WebSocket { port, .. } => *port,
        }
    }

    /// `ws://` or `wss://`.
    pub fn is_websocket(&self) -> bool {
        matches!(self, ServerAddr::WebSocket { .. })
    }

    /// `wss://` (TLS to the server or its proxy).
    pub fn is_tls(&self) -> bool {
        matches!(self, ServerAddr::WebSocket { tls: true, .. })
    }

    /// Full URL of `suffix` below this WebSocket base (`None` for TCP).
    pub fn ws_url(&self, suffix: &str) -> Option<String> {
        let ServerAddr::WebSocket { tls, path, .. } = self else {
            return None;
        };
        let scheme = if *tls { "wss" } else { "ws" };
        let mut url = format!("{scheme}://{}{path}{suffix}", self.authority());
        if path.is_empty() && suffix.is_empty() {
            url.push('/');
        }
        Some(url)
    }

    /// `<base>/v1/rendezvous` (`None` for TCP).
    pub fn rendezvous_url(&self) -> Option<String> {
        self.ws_url(WS_RENDEZVOUS_PATH)
    }

    /// `<base>/v1/relay` (`None` for TCP).
    pub fn relay_url(&self) -> Option<String> {
        self.ws_url(WS_RELAY_PATH)
    }

    /// `host:port` for TCP; for WebSocket the port is left out when it is the
    /// scheme's default (so the HTTP `Host` header matches what proxies expect).
    fn authority(&self) -> String {
        let host = match self.host() {
            h if h.contains(':') => format!("[{h}]"),
            h => h.to_string(),
        };
        match self {
            ServerAddr::Tcp { port, .. } => format!("{host}:{port}"),
            ServerAddr::WebSocket { tls, port, .. } => {
                let default = if *tls {
                    WSS_DEFAULT_PORT
                } else {
                    WS_DEFAULT_PORT
                };
                if *port == default {
                    host
                } else {
                    format!("{host}:{port}")
                }
            }
        }
    }
}

impl fmt::Display for ServerAddr {
    /// Canonical form: `host:port` or `wss://host[:port][/base]`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ServerAddr::Tcp { .. } => f.write_str(&self.authority()),
            ServerAddr::WebSocket { tls, path, .. } => {
                let scheme = if *tls { "wss" } else { "ws" };
                write!(f, "{scheme}://{}{path}", self.authority())
            }
        }
    }
}

impl std::str::FromStr for ServerAddr {
    type Err = NetError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        ServerAddr::parse(s)
    }
}

/// `host`, `host:port`, `ip`, `ip:port`, `[v6]` or `[v6]:port`.
fn parse_tcp(s: &str) -> Option<(String, u16)> {
    if s.is_empty() {
        return None;
    }
    if let Ok(sa) = s.parse::<SocketAddr>() {
        return Some((sa.ip().to_string(), sa.port()));
    }
    if let Ok(ip) = s
        .trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
    {
        return Some((ip.to_string(), DEFAULT_RENDEZVOUS_PORT));
    }
    match s.rsplit_once(':') {
        None => Some((s.to_string(), DEFAULT_RENDEZVOUS_PORT)),
        Some((host, port)) if !host.is_empty() && !host.contains(':') => {
            Some((host.to_string(), parse_port(port)?))
        }
        Some(_) => None,
    }
}

/// The part after `ws://` / `wss://`: `host[:port][/path]`.
fn parse_ws(tls: bool, rest: &str) -> Option<ServerAddr> {
    let (authority, path) = match rest.find('/') {
        Some(i) => rest.split_at(i),
        None => (rest, ""),
    };
    if authority.is_empty() || authority.contains(['@', '?', '#']) {
        return None;
    }
    let default_port = if tls {
        WSS_DEFAULT_PORT
    } else {
        WS_DEFAULT_PORT
    };
    let (host, port) = if let Some(after) = authority.strip_prefix('[') {
        let (v6, tail) = after.split_once(']')?;
        let ip: Ipv6Addr = v6.parse().ok()?;
        let port = match tail {
            "" => default_port,
            t => parse_port(t.strip_prefix(':')?)?,
        };
        (ip.to_string(), port)
    } else {
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) => (h, parse_port(p)?),
            None => (authority, default_port),
        };
        if !valid_host(host) {
            return None;
        }
        (host.to_ascii_lowercase(), port)
    };
    let path = path.trim_end_matches('/');
    let path_ok = path.len() <= MAX_URL_PATH_LEN
        && path
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~/%".contains(&b));
    if !path_ok {
        return None;
    }
    Some(ServerAddr::WebSocket {
        tls,
        host,
        port,
        path: path.to_string(),
    })
}

fn parse_port(p: &str) -> Option<u16> {
    if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    p.parse::<u16>().ok().filter(|&port| port != 0)
}

/// Host name or IPv4 literal as allowed in a URL authority (no brackets).
fn valid_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && !host.starts_with(['.', '-'])
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_'))
}

// ---------------------------------------------------------------------------
// Dialing
// ---------------------------------------------------------------------------

/// The rustls client configuration for `wss://`: ring crypto, Mozilla root
/// store (`webpki-roots`), TLS 1.2 + 1.3, ALPN `http/1.1`. Built once.
pub fn tls_client_config() -> Result<Arc<rustls::ClientConfig>, NetError> {
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    if let Some(cfg) = CONFIG.get() {
        return Ok(cfg.clone());
    }
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    // ring is already in the build (snow uses it), so TLS adds no C/cmake
    // toolchain needs (static Linux builds). rustls 0.23.48 deprecates it only
    // because it lacks post-quantum hybrid key exchange (aws-lc-rs has it).
    // This TLS layer protects rendezvous metadata; sessions are E2E Noise.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| NetError::Tls(e.to_string()))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(CONFIG.get_or_init(|| Arc::new(cfg)).clone())
}

/// The TLS connector used to dial `addr`: `Some` for `wss://`, `None` for
/// `ws://` and raw TCP.
pub fn tls_connector_for(addr: &ServerAddr) -> Result<Option<TlsConnector>, NetError> {
    if addr.is_tls() {
        Ok(Some(TlsConnector::from(tls_client_config()?)))
    } else {
        Ok(None)
    }
}

/// Connect to `addr`. For WebSocket addresses, `ws_suffix` is appended to
/// the base path (e.g. [`WS_RENDEZVOUS_PATH`], or `""` for a full relay URL).
/// Returns the stream and the IP of the TCP peer (the proxy, behind one).
/// No timeout of its own.
pub(crate) async fn dial(
    addr: &ServerAddr,
    ws_suffix: &str,
) -> Result<(Transport, IpAddr), NetError> {
    let stream = TcpStream::connect((addr.host(), addr.port())).await?;
    stream.set_nodelay(true)?;
    let peer_ip = stream.peer_addr()?.ip();
    let Some(url) = addr.ws_url(ws_suffix) else {
        return Ok((Transport::from_inner(Inner::Tcp(stream)), peer_ip));
    };
    let inner = match tls_connector_for(addr)? {
        None => {
            let ws = ws_client_handshake(&url, stream).await?;
            Inner::Ws(Box::new(WsStream::new(ws, Some(WS_PING_INTERVAL))))
        }
        Some(connector) => {
            let name = rustls::pki_types::ServerName::try_from(addr.host().to_string())
                .map_err(|_| NetError::InvalidAddress(addr.to_string()))?;
            let tls = connector
                .connect(name, stream)
                .await
                .map_err(|e| NetError::Tls(e.to_string()))?;
            let ws = ws_client_handshake(&url, tls).await?;
            Inner::Wss(Box::new(WsStream::new(ws, Some(WS_PING_INTERVAL))))
        }
    };
    Ok((Transport::from_inner(inner), peer_ip))
}

async fn ws_client_handshake<S>(url: &str, stream: S) -> Result<WebSocketStream<S>, NetError>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let (ws, _response) =
        tokio_tungstenite::client_async_with_config(url, stream, Some(ws_config()))
            .await
            .map_err(ws_error)?;
    Ok(ws)
}

fn ws_error(e: tungstenite::Error) -> NetError {
    match e {
        tungstenite::Error::Io(e) => NetError::Io(e),
        tungstenite::Error::Http(resp) => {
            NetError::WebSocket(format!("server answered HTTP {}", resp.status()))
        }
        other => NetError::WebSocket(other.to_string()),
    }
}

// ---------------------------------------------------------------------------
// Byte streams
// ---------------------------------------------------------------------------

/// A connected byte stream to the rendezvous server or the relay: raw TCP,
/// WebSocket, or WebSocket over TLS. Implements `AsyncRead` + `AsyncWrite`.
pub struct Transport {
    inner: Inner,
}

enum Inner {
    Tcp(TcpStream),
    Ws(Box<WsStream<TcpStream>>),
    Wss(Box<WsStream<TlsStream<TcpStream>>>),
}

impl Transport {
    fn from_inner(inner: Inner) -> Self {
        Self { inner }
    }

    /// Carried in WebSocket messages (`ws://` or `wss://`).
    pub fn is_websocket(&self) -> bool {
        !matches!(self.inner, Inner::Tcp(_))
    }

    /// Wrapped in TLS (`wss://`).
    pub fn is_tls(&self) -> bool {
        matches!(self.inner, Inner::Wss(_))
    }
}

impl fmt::Debug for Transport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let kind = match self.inner {
            Inner::Tcp(_) => "tcp",
            Inner::Ws(_) => "ws",
            Inner::Wss(_) => "wss",
        };
        f.debug_tuple("Transport").field(&kind).finish()
    }
}

macro_rules! delegate {
    ($self:ident, $s:ident => $e:expr) => {
        match &mut $self.get_mut().inner {
            Inner::Tcp($s) => {
                let $s = Pin::new($s);
                $e
            }
            Inner::Ws($s) => {
                let $s = Pin::new($s.as_mut());
                $e
            }
            Inner::Wss($s) => {
                let $s = Pin::new($s.as_mut());
                $e
            }
        }
    };
}

impl AsyncRead for Transport {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        delegate!(self, s => s.poll_read(cx, buf))
    }
}

impl AsyncWrite for Transport {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        delegate!(self, s => s.poll_write(cx, buf))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        delegate!(self, s => s.poll_flush(cx))
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        delegate!(self, s => s.poll_shutdown(cx))
    }
}

/// Byte-stream adapter over a WebSocket (client or server side).
///
/// * Writes become binary messages of at most [`WS_WRITE_CHUNK`] bytes.
/// * Reads return the payload of binary messages; ping/pong frames are
///   handled (pongs are sent automatically), a close frame or a closed
///   connection reads as EOF, a text message is an `InvalidData` error.
/// * Keep-alive: with a ping interval, a ping is sent every interval. The
///   timer is driven by `poll_read`, which every user of a long-lived
///   connection keeps polling (the channel reader task, the rendezvous loop,
///   the relay splice). Pings never appear in the byte stream.
/// * `poll_shutdown` sends a close frame. WebSocket has no half-close: once
///   either side has sent a close frame, the other can no longer write.
pub struct WsStream<S> {
    ws: WebSocketStream<S>,
    read_buf: Bytes,
    read_eof: bool,
    ping: Option<Keepalive>,
}

struct Keepalive {
    interval: Duration,
    sleep: Pin<Box<tokio::time::Sleep>>,
    /// A ping is due but not yet queued (the sink was busy).
    due: bool,
    /// A ping was queued and still needs flushing.
    flushing: bool,
}

impl<S> WsStream<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    /// Wrap an established WebSocket. `ping_interval`: `None` disables pings.
    pub fn new(ws: WebSocketStream<S>, ping_interval: Option<Duration>) -> Self {
        let ping = ping_interval
            .filter(|d| !d.is_zero())
            .map(|interval| Keepalive {
                interval,
                sleep: Box::pin(tokio::time::sleep(interval)),
                due: false,
                flushing: false,
            });
        Self {
            ws,
            read_buf: Bytes::new(),
            read_eof: false,
            ping,
        }
    }

    /// The underlying transport stream.
    pub fn get_ref(&self) -> &S {
        self.ws.get_ref()
    }

    /// Send a ping when due. Failures only disable the keep-alive: real
    /// connection errors surface through the read and write paths.
    fn poll_keepalive(&mut self, cx: &mut Context<'_>) {
        let Some(k) = self.ping.as_mut() else {
            return;
        };
        while k.sleep.as_mut().poll(cx).is_ready() {
            k.due = true;
            let next = tokio::time::Instant::now() + k.interval;
            k.sleep.as_mut().reset(next);
        }
        if let Err(e) = k.send_ping(Pin::new(&mut self.ws), cx) {
            tracing::debug!(error = %e, "WebSocket ping failed; keep-alive disabled");
            self.ping = None;
        }
    }
}

impl Keepalive {
    /// Queue a due ping and push it out without blocking the caller.
    fn send_ping<S>(
        &mut self,
        mut ws: Pin<&mut WebSocketStream<S>>,
        cx: &mut Context<'_>,
    ) -> Result<(), tungstenite::Error>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        if self.due {
            match ws.as_mut().poll_ready(cx) {
                Poll::Ready(Ok(())) => {
                    ws.as_mut().start_send(Message::Ping(Bytes::new()))?;
                    self.due = false;
                    self.flushing = true;
                }
                Poll::Ready(Err(e)) => return Err(e),
                Poll::Pending => {}
            }
        }
        if self.flushing {
            match ws.as_mut().poll_flush(cx) {
                Poll::Ready(Ok(())) => self.flushing = false,
                Poll::Ready(Err(e)) => return Err(e),
                Poll::Pending => {}
            }
        }
        Ok(())
    }
}

fn ws_to_io(e: tungstenite::Error) -> io::Error {
    match e {
        tungstenite::Error::Io(e) => e,
        tungstenite::Error::ConnectionClosed | tungstenite::Error::AlreadyClosed => {
            io::Error::new(io::ErrorKind::BrokenPipe, "WebSocket closed")
        }
        e @ (tungstenite::Error::Capacity(_) | tungstenite::Error::Protocol(_)) => {
            io::Error::new(io::ErrorKind::InvalidData, e)
        }
        other => io::Error::other(other),
    }
}

impl<S> AsyncRead for WsStream<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        let this = self.get_mut();
        this.poll_keepalive(cx);
        loop {
            if !this.read_buf.is_empty() {
                let n = this.read_buf.len().min(buf.remaining());
                buf.put_slice(&this.read_buf.split_to(n));
                return Poll::Ready(Ok(()));
            }
            if this.read_eof {
                return Poll::Ready(Ok(()));
            }
            match ready!(Pin::new(&mut this.ws).poll_next(cx)) {
                // A peer that drops the connection without a close frame is
                // the same as a TCP FIN: EOF. Truncation is still caught one
                // layer up (length-delimited frames, Noise).
                None
                | Some(Ok(Message::Close(_)))
                | Some(Err(tungstenite::Error::Protocol(
                    tungstenite::error::ProtocolError::ResetWithoutClosingHandshake,
                ))) => this.read_eof = true,
                Some(Ok(Message::Binary(data))) => this.read_buf = data,
                Some(Ok(Message::Ping(_) | Message::Pong(_) | Message::Frame(_))) => {}
                Some(Ok(Message::Text(_))) => {
                    return Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        "unexpected WebSocket text message",
                    )));
                }
                Some(Err(e)) => return Poll::Ready(Err(ws_to_io(e))),
            }
        }
    }
}

impl<S> AsyncWrite for WsStream<S>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        if buf.is_empty() {
            return Poll::Ready(Ok(0));
        }
        let this = self.get_mut();
        let mut ws = Pin::new(&mut this.ws);
        ready!(ws.as_mut().poll_ready(cx)).map_err(ws_to_io)?;
        let n = buf.len().min(WS_WRITE_CHUNK);
        ws.start_send(Message::Binary(Bytes::copy_from_slice(&buf[..n])))
            .map_err(ws_to_io)?;
        Poll::Ready(Ok(n))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().ws)
            .poll_flush(cx)
            .map_err(ws_to_io)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.get_mut().ws)
            .poll_close(cx)
            .map_err(ws_to_io)
    }
}

impl<S> fmt::Debug for WsStream<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WsStream")
            .field("buffered", &self.read_buf.len())
            .field("eof", &self.read_eof)
            .field("ping", &self.ping.as_ref().map(|k| k.interval))
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::{SinkExt, StreamExt};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    use tokio_tungstenite::tungstenite::protocol::Role;

    fn parse(s: &str) -> Option<ServerAddr> {
        ServerAddr::parse(s).ok()
    }

    fn ws(tls: bool, host: &str, port: u16, path: &str) -> Option<ServerAddr> {
        Some(ServerAddr::WebSocket {
            tls,
            host: host.into(),
            port,
            path: path.into(),
        })
    }

    #[test]
    fn parses_both_address_forms() {
        // Raw TCP (today's form).
        let tcp = |h: &str, p| {
            Some(ServerAddr::Tcp {
                host: h.into(),
                port: p,
            })
        };
        assert_eq!(parse("example.com"), tcp("example.com", 47800));
        assert_eq!(parse(" example.com:9000 "), tcp("example.com", 9000));
        assert_eq!(parse("10.0.0.1:1"), tcp("10.0.0.1", 1));
        assert_eq!(parse("[::1]:5000"), tcp("::1", 5000));
        assert_eq!(parse("::1"), tcp("::1", 47800));

        // WebSocket URLs.
        assert_eq!(
            parse("wss://Remote.Example.org"),
            ws(true, "remote.example.org", 443, "")
        );
        assert_eq!(
            parse("WSS://remote.example.org:8443/kr/"),
            ws(true, "remote.example.org", 8443, "/kr")
        );
        assert_eq!(
            parse("ws://127.0.0.1:8080"),
            ws(false, "127.0.0.1", 8080, "")
        );
        assert_eq!(parse("ws://h/"), ws(false, "h", 80, ""));
        assert_eq!(
            parse("wss://[2001:db8::1]"),
            ws(true, "2001:db8::1", 443, "")
        );
        assert_eq!(
            parse("wss://[2001:db8::1]:9443/a/b"),
            ws(true, "2001:db8::1", 9443, "/a/b")
        );

        for bad in [
            "",
            "   ",
            "host:0",
            "host:99999",
            "host:x",
            ":80",
            "https://example.com",
            "http://example.com",
            "tcp://example.com",
            "wss://",
            "wss:///path",
            "wss://user@example.com",
            "wss://example.com?x=1",
            "wss://example.com/a?x=1",
            "wss://example.com/#frag",
            "wss://example.com:0",
            "wss://example.com:65536",
            "wss://example.com:",
            "wss://exa mple.com",
            "wss://2001:db8::1",
            "wss://[not-v6]",
            "wss://.example.com",
            "wss://example.com/a b",
        ] {
            assert!(
                ServerAddr::parse(bad).is_err(),
                "{bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn canonical_form_and_urls() {
        let canon = |s: &str| ServerAddr::parse(s).unwrap().to_string();
        assert_eq!(canon("example.com"), "example.com:47800");
        assert_eq!(canon("::1"), "[::1]:47800");
        assert_eq!(
            canon("wss://Remote.Example.org:443/"),
            "wss://remote.example.org"
        );
        assert_eq!(canon("wss://h:8443/kr//"), "wss://h:8443/kr");
        assert_eq!(canon("ws://h:80"), "ws://h");
        assert_eq!(canon("wss://[2001:db8::1]:443"), "wss://[2001:db8::1]");
        // The canonical form parses back to the same address.
        for s in ["wss://h:8443/kr", "ws://[::1]:8080", "h:1"] {
            let a = ServerAddr::parse(s).unwrap();
            assert_eq!(ServerAddr::parse(&a.to_string()).unwrap(), a);
        }

        let a = ServerAddr::parse("wss://koompiremote.example.org").unwrap();
        assert!(a.is_websocket() && a.is_tls());
        assert_eq!(a.port(), 443);
        assert_eq!(
            a.rendezvous_url().unwrap(),
            "wss://koompiremote.example.org/v1/rendezvous"
        );
        assert_eq!(
            a.relay_url().unwrap(),
            "wss://koompiremote.example.org/v1/relay"
        );
        assert_eq!(a.ws_url("").unwrap(), "wss://koompiremote.example.org/");
        let b = ServerAddr::parse("ws://10.0.0.5:8080/base").unwrap();
        assert!(b.is_websocket() && !b.is_tls());
        assert_eq!(b.relay_url().unwrap(), "ws://10.0.0.5:8080/base/v1/relay");
        let t = ServerAddr::parse("10.0.0.5").unwrap();
        assert!(!t.is_websocket() && !t.is_tls());
        assert_eq!(t.rendezvous_url(), None);
    }

    #[test]
    fn wss_gets_a_rustls_connector_and_others_do_not() {
        let wss = ServerAddr::parse("wss://remote.example.org").unwrap();
        assert!(tls_connector_for(&wss).unwrap().is_some());
        for plain in ["ws://remote.example.org", "remote.example.org:47800"] {
            let addr = ServerAddr::parse(plain).unwrap();
            assert!(tls_connector_for(&addr).unwrap().is_none(), "{plain}");
        }
        let cfg = tls_client_config().unwrap();
        assert_eq!(cfg.alpn_protocols, vec![b"http/1.1".to_vec()]);
        // Mozilla's root store is compiled in (no OS / OpenSSL trust store).
        assert!(webpki_roots::TLS_SERVER_ROOTS.len() > 100);
        // Cached: the same config every time.
        assert!(Arc::ptr_eq(&cfg, &tls_client_config().unwrap()));
    }

    #[tokio::test]
    async fn wss_dial_starts_tls_with_sni() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut hello = vec![0u8; 2048];
            let n = s.read(&mut hello).await.unwrap();
            hello.truncate(n);
            hello // dropping the socket aborts the handshake
        });
        let addr = ServerAddr::parse(&format!("wss://localhost:{port}")).unwrap();
        let result = dial(&addr, WS_RENDEZVOUS_PATH).await;
        let hello = server.await.unwrap();
        // TLS record type 22 (handshake), ClientHello, with the server name.
        assert_eq!(hello.first(), Some(&0x16), "not a TLS record: {hello:?}");
        assert_eq!(hello.get(5), Some(&0x01), "not a ClientHello");
        assert!(hello.windows(9).any(|w| w == b"localhost"), "SNI missing");
        assert!(matches!(result, Err(NetError::Tls(_))), "{result:?}");
    }

    #[tokio::test]
    async fn ws_dial_requests_the_path_below_the_base() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (s, _) = listener.accept().await.unwrap();
            let mut seen = None;
            let ws = tokio_tungstenite::accept_hdr_async(
                s,
                |req: &tungstenite::handshake::server::Request,
                 resp: tungstenite::handshake::server::Response| {
                    let host = req
                        .headers()
                        .get("host")
                        .map(|h| h.to_str().unwrap().to_string());
                    seen = Some((req.uri().path().to_string(), host));
                    Ok(resp)
                },
            )
            .await
            .unwrap();
            let mut io = WsStream::new(ws, None);
            let mut buf = [0u8; 5];
            io.read_exact(&mut buf).await.unwrap();
            io.write_all(&buf).await.unwrap();
            io.flush().await.unwrap();
            seen.unwrap()
        });
        let addr = ServerAddr::parse(&format!("ws://127.0.0.1:{port}/base/")).unwrap();
        let (mut t, ip) = dial(&addr, WS_RENDEZVOUS_PATH).await.unwrap();
        assert!(t.is_websocket() && !t.is_tls());
        assert_eq!(ip, IpAddr::from([127, 0, 0, 1]));
        t.write_all(b"hello").await.unwrap();
        t.flush().await.unwrap();
        let mut back = [0u8; 5];
        t.read_exact(&mut back).await.unwrap();
        assert_eq!(&back, b"hello");
        let (path, host) = server.await.unwrap();
        assert_eq!(path, "/base/v1/rendezvous");
        assert_eq!(host.as_deref(), Some(format!("127.0.0.1:{port}").as_str()));
    }

    #[tokio::test]
    async fn ws_dial_reports_http_errors() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            let mut buf = [0u8; 1024];
            let _ = s.read(&mut buf).await;
            let _ = s
                .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")
                .await;
        });
        let addr = ServerAddr::parse(&format!("ws://127.0.0.1:{port}")).unwrap();
        match dial(&addr, WS_RENDEZVOUS_PATH).await {
            Err(NetError::WebSocket(m)) => assert!(m.contains("404"), "{m}"),
            other => panic!("expected a WebSocket error, got {other:?}"),
        }
    }

    /// A client `WsStream` and the raw server end of the same WebSocket.
    async fn ws_pair(
        ping: Option<Duration>,
    ) -> (
        WsStream<tokio::io::DuplexStream>,
        WebSocketStream<tokio::io::DuplexStream>,
    ) {
        let (a, b) = tokio::io::duplex(1 << 20);
        let client = WebSocketStream::from_raw_socket(a, Role::Client, Some(ws_config())).await;
        let server = WebSocketStream::from_raw_socket(b, Role::Server, Some(ws_config())).await;
        (WsStream::new(client, ping), server)
    }

    #[tokio::test]
    async fn byte_stream_over_websocket_messages() {
        let (mut io, mut raw) = ws_pair(None).await;
        // Large writes are split into binary messages of at most WS_WRITE_CHUNK.
        let data: Vec<u8> = (0..300_000u32).map(|i| (i % 251) as u8).collect();
        let writer = {
            let data = data.clone();
            tokio::spawn(async move {
                io.write_all(&data).await.unwrap();
                io.flush().await.unwrap();
                io
            })
        };
        let mut got = Vec::new();
        while got.len() < data.len() {
            match raw.next().await.unwrap().unwrap() {
                Message::Binary(b) => {
                    assert!(b.len() <= WS_WRITE_CHUNK, "message of {} bytes", b.len());
                    got.extend_from_slice(&b);
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        assert_eq!(got, data);
        let mut io = writer.await.unwrap();

        // Reads reassemble across message boundaries and partial reads.
        raw.send(Message::Binary(Bytes::from_static(b"abc")))
            .await
            .unwrap();
        raw.send(Message::Binary(Bytes::from_static(b"defgh")))
            .await
            .unwrap();
        let mut buf = [0u8; 2];
        io.read_exact(&mut buf).await.unwrap();
        assert_eq!(&buf, b"ab");
        let mut rest = [0u8; 6];
        io.read_exact(&mut rest).await.unwrap();
        assert_eq!(&rest, b"cdefgh");

        // A close frame reads as EOF; shutdown sends one.
        raw.close(None).await.unwrap();
        assert_eq!(io.read(&mut buf).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn dropped_connection_without_close_frame_reads_as_eof() {
        let (a, b) = tokio::io::duplex(1 << 16);
        let client = WebSocketStream::from_raw_socket(a, Role::Client, Some(ws_config())).await;
        let mut server = WsStream::new(
            WebSocketStream::from_raw_socket(b, Role::Server, Some(ws_config())).await,
            None,
        );
        drop(client); // like a process exiting: no close frame
        let mut buf = [0u8; 8];
        assert_eq!(server.read(&mut buf).await.unwrap(), 0);
        assert_eq!(server.read(&mut buf).await.unwrap(), 0);
    }

    #[tokio::test]
    async fn text_message_is_a_protocol_error() {
        let (mut io, mut raw) = ws_pair(None).await;
        raw.send(Message::text("nope")).await.unwrap();
        let mut buf = [0u8; 8];
        let err = io.read(&mut buf).await.unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[tokio::test]
    async fn keepalive_pings_while_idle_and_answers_pings() {
        let (mut io, mut raw) = ws_pair(Some(Duration::from_millis(50))).await;
        // The adapter side only waits for data (like the channel reader task).
        let reader = tokio::spawn(async move {
            let mut buf = [0u8; 4];
            io.read_exact(&mut buf).await.map(|_| buf)
        });
        let started = std::time::Instant::now();
        let mut pings = 0;
        raw.send(Message::Ping(Bytes::from_static(b"hi")))
            .await
            .unwrap();
        let mut pong = false;
        while pings < 4 || !pong {
            let msg = tokio::time::timeout(Duration::from_secs(5), raw.next())
                .await
                .expect("no keep-alive traffic")
                .unwrap()
                .unwrap();
            match msg {
                Message::Ping(_) => pings += 1,
                Message::Pong(p) => {
                    assert_eq!(&p[..], b"hi");
                    pong = true;
                }
                other => panic!("unexpected {other:?}"),
            }
        }
        assert!(
            started.elapsed() >= Duration::from_millis(150),
            "pinged too fast"
        );
        // Pings never show up in the byte stream.
        raw.send(Message::Binary(Bytes::from_static(b"data")))
            .await
            .unwrap();
        assert_eq!(&reader.await.unwrap().unwrap(), b"data");
    }

    #[tokio::test]
    async fn no_pings_without_interval() {
        let (mut io, mut raw) = ws_pair(None).await;
        let reader = tokio::spawn(async move {
            let mut buf = [0u8; 1];
            let _ = io.read(&mut buf).await;
        });
        let quiet = tokio::time::timeout(Duration::from_millis(200), raw.next()).await;
        assert!(quiet.is_err(), "unexpected traffic: {quiet:?}");
        reader.abort();
    }
}
