//! WebSocket transport tests: in-process kr-server with a plain `ws://`
//! listener on localhost (TLS is the proxy's job) and real kr-net clients.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::{SinkExt, StreamExt};
use kr_net::framing::control_codec;
use kr_net::{
    ConnectFailure, Identity, IncomingOffer, NetError, NetStatus, RelayAddr, RelayRole,
    RendezvousConfig, RendezvousEvent, RendezvousHandle, SessionMsg, WsStream, dial_relay,
    open_host_channel, open_viewer_channel, spawn_rendezvous_with,
};
use kr_proto::rendezvous::{ClientMsg, ServerMsg};
use kr_proto::session::ClipboardData;
use kr_server::{RateLimit, Server, ServerConfig};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_util::codec::{Framed, LengthDelimitedCodec};

const WAIT: Duration = Duration::from_secs(10);

fn init_tracing() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_test_writer()
        .try_init();
}

fn ws_config() -> ServerConfig {
    ServerConfig {
        rendezvous_addr: "127.0.0.1:0".parse().unwrap(),
        relay_addr: "127.0.0.1:0".parse().unwrap(),
        ws_addr: Some("127.0.0.1:0".parse().unwrap()),
        conn_rate: RateLimit::UNLIMITED,
        connect_rate: RateLimit::UNLIMITED,
        ..ServerConfig::default()
    }
}

struct TestServer {
    rendezvous: SocketAddr,
    relay: SocketAddr,
    ws: SocketAddr,
    task: JoinHandle<()>,
}

impl TestServer {
    async fn start(cfg: ServerConfig) -> Self {
        init_tracing();
        let server = Server::bind(cfg).await.expect("bind");
        let (rendezvous, relay) = (server.rendezvous_addr(), server.relay_addr());
        let ws = server.ws_addr().expect("ws listener");
        let task = tokio::spawn(server.run());
        Self {
            rendezvous,
            relay,
            ws,
            task,
        }
    }

    fn ws_url(&self) -> String {
        format!("ws://{}", self.ws)
    }

    async fn stop(self) {
        self.task.abort();
        let _ = self.task.await;
    }
}

struct Client {
    identity: Arc<Identity>,
    handle: RendezvousHandle,
    events: mpsc::Receiver<RendezvousEvent>,
}

fn fast_client_config() -> RendezvousConfig {
    RendezvousConfig {
        backoff_min: Duration::from_millis(50),
        backoff_max: Duration::from_millis(400),
        ..RendezvousConfig::default()
    }
}

/// A kr-net client registered at `server` (`host:port` or `ws://...`).
async fn online_client(server: &str) -> Client {
    let identity = Arc::new(Identity::generate().unwrap());
    let (handle, events) =
        spawn_rendezvous_with(server.to_string(), identity.clone(), fast_client_config());
    let mut watch = handle.status_watch();
    let status = *timeout(WAIT, watch.wait_for(|s| matches!(s, NetStatus::Online(_))))
        .await
        .expect("client did not come online")
        .expect("client gone");
    assert_eq!(status, NetStatus::Online(identity.peer_id()));
    Client {
        identity,
        handle,
        events,
    }
}

async fn next_incoming(events: &mut mpsc::Receiver<RendezvousEvent>) -> IncomingOffer {
    timeout(WAIT, async {
        loop {
            if let RendezvousEvent::Incoming(offer) = events.recv().await.expect("events ended") {
                return offer;
            }
        }
    })
    .await
    .expect("no Incoming event")
}

/// Viewer connects to host, both open the E2E channel, and messages (one of
/// several MB, i.e. many Noise chunks and WebSocket messages) flow both ways.
async fn session_roundtrip(viewer: &Client, host: &mut Client) -> (RelayAddr, RelayAddr) {
    let offer = viewer
        .handle
        .connect(host.identity.peer_id())
        .await
        .expect("connect");
    let incoming = next_incoming(&mut host.events).await;
    let (vc, hc) = tokio::join!(
        open_viewer_channel(&offer, &viewer.identity),
        open_host_channel(&incoming, &host.identity)
    );
    let (mut vc, mut hc) = (vc.expect("viewer channel"), hc.expect("host channel"));
    assert_eq!(vc.peer_public_key(), host.identity.public_key());
    assert_eq!(hc.peer_public_key(), viewer.identity.public_key());

    let big = SessionMsg::Clipboard(ClipboardData::Text("k".repeat(3 * 1024 * 1024 + 7)));
    let (sent, got) = tokio::join!(vc.send(&big), hc.recv());
    sent.unwrap();
    assert_eq!(got.unwrap(), Some(big));
    let hello = SessionMsg::Chat {
        text: "hello from the host".into(),
    };
    hc.send(&hello).await.unwrap();
    assert_eq!(vc.recv().await.unwrap(), Some(hello));
    (offer.relay, incoming.relay)
}

#[tokio::test]
async fn ws_rendezvous_register_connect_and_session() {
    let server = TestServer::start(ws_config()).await;
    let viewer = online_client(&server.ws_url()).await;
    let mut host = online_client(&server.ws_url()).await;
    let (viewer_relay, host_relay) = session_roundtrip(&viewer, &mut host).await;
    // No --public-url: "same server" relay, resolved from the client's own URL.
    let expected = RelayAddr::websocket(format!("ws://{}/v1/relay", server.ws));
    assert_eq!(viewer_relay, expected);
    assert_eq!(host_relay, expected);
    server.stop().await;
}

#[tokio::test]
async fn mixed_tcp_and_ws_pairing_both_ways() {
    let server = TestServer::start(ws_config()).await;
    let tcp = server.rendezvous.to_string();
    let ws = server.ws_url();

    // Host on TCP, viewer on WebSocket.
    let viewer = online_client(&ws).await;
    let mut host = online_client(&tcp).await;
    let (viewer_relay, host_relay) = session_roundtrip(&viewer, &mut host).await;
    assert!(
        matches!(viewer_relay, RelayAddr::WebSocket { .. }),
        "{viewer_relay:?}"
    );
    assert_eq!(host_relay, RelayAddr::tcp("127.0.0.1", server.relay.port()));

    // Host on WebSocket, viewer on TCP.
    let viewer = online_client(&tcp).await;
    let mut host = online_client(&ws).await;
    let (viewer_relay, host_relay) = session_roundtrip(&viewer, &mut host).await;
    assert_eq!(
        viewer_relay,
        RelayAddr::tcp("127.0.0.1", server.relay.port())
    );
    assert!(
        matches!(host_relay, RelayAddr::WebSocket { .. }),
        "{host_relay:?}"
    );
    server.stop().await;
}

#[tokio::test]
async fn relay_splices_raw_bytes_over_ws_and_mixed() {
    let server = TestServer::start(ws_config()).await;
    for (viewer_server, host_server) in [
        (server.ws_url(), server.ws_url()),
        (server.ws_url(), server.rendezvous.to_string()),
    ] {
        let viewer = online_client(&viewer_server).await;
        let mut host = online_client(&host_server).await;
        let offer = viewer
            .handle
            .connect(host.identity.peer_id())
            .await
            .unwrap();
        let incoming = next_incoming(&mut host.events).await;
        let mut a = dial_relay(&offer.relay, &offer.token, RelayRole::Initiator)
            .await
            .unwrap();
        let mut b = dial_relay(&incoming.relay, &incoming.token, RelayRole::Responder)
            .await
            .unwrap();
        assert!(a.is_websocket());

        let data: Vec<u8> = (0..1_000_000u32).map(|i| (i * 7 % 256) as u8).collect();
        let to_send = data.clone();
        let writer = tokio::spawn(async move {
            a.write_all(&to_send).await.unwrap();
            a.flush().await.unwrap();
            a
        });
        let mut got = vec![0u8; data.len()];
        timeout(WAIT, b.read_exact(&mut got))
            .await
            .expect("relay stalled")
            .unwrap();
        assert!(got == data, "relayed bytes differ");
        // And back.
        b.write_all(b"pong").await.unwrap();
        b.flush().await.unwrap();
        let mut a = writer.await.unwrap();
        let mut back = [0u8; 4];
        a.read_exact(&mut back).await.unwrap();
        assert_eq!(&back, b"pong");
        // Closing one side closes the other.
        a.shutdown().await.unwrap();
        drop(a);
        let mut rest = Vec::new();
        let n = timeout(WAIT, b.read_to_end(&mut rest))
            .await
            .expect("close not propagated");
        assert!(n.map(|n| n == 0).unwrap_or(true));
    }
    server.stop().await;
}

#[tokio::test]
async fn public_url_is_advertised_to_websocket_clients_only() {
    let cfg = ServerConfig {
        public_url: Some(kr_net::ServerAddr::parse("wss://127.0.0.1:9443/kr").unwrap()),
        ..ws_config()
    };
    let server = TestServer::start(cfg).await;
    let ws_viewer = online_client(&server.ws_url()).await;
    let mut tcp_host = online_client(&server.rendezvous.to_string()).await;
    let offer = ws_viewer
        .handle
        .connect(tcp_host.identity.peer_id())
        .await
        .unwrap();
    assert_eq!(
        offer.relay,
        RelayAddr::websocket("wss://127.0.0.1:9443/kr/v1/relay")
    );
    let incoming = next_incoming(&mut tcp_host.events).await;
    assert_eq!(
        incoming.relay,
        RelayAddr::tcp("127.0.0.1", server.relay.port())
    );
    server.stop().await;

    // A non-WebSocket public URL is a configuration error.
    let bad = ServerConfig {
        public_url: Some(kr_net::ServerAddr::parse("example.org:443").unwrap()),
        ..ws_config()
    };
    assert!(Server::bind(bad).await.is_err());
}

/// Send raw bytes to the WebSocket listener and return the whole response.
async fn http(addr: SocketAddr, request: &[u8]) -> String {
    let mut s = TcpStream::connect(addr).await.unwrap();
    s.write_all(request).await.unwrap();
    let mut out = Vec::new();
    let _ = timeout(WAIT, s.read_to_end(&mut out))
        .await
        .expect("no response");
    String::from_utf8_lossy(&out).into_owned()
}

#[tokio::test]
async fn health_404_and_bad_upgrades() {
    let cfg = ServerConfig {
        handshake_timeout: Duration::from_millis(300),
        ..ws_config()
    };
    let server = TestServer::start(cfg).await;
    let addr = server.ws;

    let r = http(addr, b"GET /health HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert!(r.starts_with("HTTP/1.1 200 OK\r\n"), "{r}");
    assert!(r.ends_with("\r\n\r\nok"), "{r}");
    let r = http(addr, b"HEAD /health HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert!(
        r.starts_with("HTTP/1.1 200 OK\r\n") && r.ends_with("\r\n\r\n"),
        "{r}"
    );
    let r = http(addr, b"GET /health?probe=1 HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert!(r.starts_with("HTTP/1.1 200 OK\r\n"), "{r}");

    for req in [
        &b"GET / HTTP/1.1\r\nHost: x\r\n\r\n"[..],
        b"GET /nope HTTP/1.1\r\nHost: x\r\n\r\n",
        b"GET /v1/rendezvous/extra HTTP/1.1\r\nHost: x\r\n\r\n",
        b"POST /v1/relay HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n",
        b"POST /health HTTP/1.1\r\nHost: x\r\nContent-Length: 0\r\n\r\n",
    ] {
        let r = http(addr, req).await;
        assert!(r.starts_with("HTTP/1.1 404 Not Found\r\n"), "{r}");
    }

    // A WebSocket route without (valid) upgrade headers.
    let r = http(addr, b"GET /v1/relay HTTP/1.1\r\nHost: x\r\n\r\n").await;
    assert!(r.starts_with("HTTP/1.1 426 "), "{r}");
    assert!(r.contains("Sec-WebSocket-Version: 13"), "{r}");
    let r = http(
        addr,
        b"GET /v1/rendezvous HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
          Sec-WebSocket-Version: 8\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
    )
    .await;
    assert!(r.starts_with("HTTP/1.1 426 "), "{r}");
    let r = http(
        addr,
        b"GET /v1/rendezvous HTTP/1.1\r\nHost: x\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
          Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: short\r\n\r\n",
    )
    .await;
    assert!(r.starts_with("HTTP/1.1 400 "), "{r}");
    let r = http(addr, b"garbage\r\n\r\n").await;
    assert!(r.starts_with("HTTP/1.1 400 "), "{r}");

    // Oversized request head.
    let mut huge = b"GET /health HTTP/1.1\r\nX-Pad: ".to_vec();
    huge.extend(std::iter::repeat_n(b'a', 10_000));
    let r = http(addr, &huge).await;
    assert!(r.starts_with("HTTP/1.1 431 "), "{r}");

    // A valid upgrade gets 101 with the RFC 6455 accept key.
    let r = {
        let mut s = TcpStream::connect(addr).await.unwrap();
        s.write_all(
            b"GET /v1/rendezvous HTTP/1.1\r\nHost: x\r\nUpgrade: WebSocket\r\nConnection: keep-alive, Upgrade\r\n\
              Sec-WebSocket-Version: 13\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\n\r\n",
        )
        .await
        .unwrap();
        let mut buf = vec![0u8; 512];
        let n = timeout(WAIT, s.read(&mut buf)).await.unwrap().unwrap();
        String::from_utf8_lossy(&buf[..n]).into_owned()
    };
    assert!(r.starts_with("HTTP/1.1 101 Switching Protocols\r\n"), "{r}");
    assert!(
        r.contains("Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo=\r\n"),
        "{r}"
    );

    // A slow handshake is cut off after handshake_timeout.
    let mut slow = TcpStream::connect(addr).await.unwrap();
    slow.write_all(b"GET /v1/rel").await.unwrap();
    let started = Instant::now();
    let mut buf = [0u8; 64];
    let n = timeout(WAIT, slow.read(&mut buf))
        .await
        .expect("slow handshake not cut off");
    assert!(matches!(n, Ok(0) | Err(_)), "{n:?}");
    assert!(started.elapsed() >= Duration::from_millis(250));
    server.stop().await;
}

/// Open a WebSocket to `path` with an optional `X-Forwarded-For` header.
async fn raw_ws(
    addr: SocketAddr,
    path: &str,
    forwarded_for: Option<&str>,
) -> Result<WebSocketStream<TcpStream>, tungstenite::Error> {
    let mut req = format!("ws://{addr}{path}").into_client_request().unwrap();
    if let Some(xff) = forwarded_for {
        req.headers_mut()
            .insert("X-Forwarded-For", HeaderValue::from_str(xff).unwrap());
    }
    let stream = TcpStream::connect(addr).await.unwrap();
    tokio_tungstenite::client_async(req, stream)
        .await
        .map(|(ws, _)| ws)
}

fn http_status(r: &Result<WebSocketStream<TcpStream>, tungstenite::Error>) -> Option<u16> {
    match r {
        Ok(_) => Some(101),
        Err(tungstenite::Error::Http(resp)) => Some(resp.status().as_u16()),
        Err(_) => None,
    }
}

#[tokio::test]
async fn forwarded_for_is_honoured_only_from_trusted_proxies() {
    // One connection per client IP, so admission shows which IP was used.
    let limits = ServerConfig {
        max_conns_per_ip: 1,
        ..ws_config()
    };

    // The test client (127.0.0.1) is the trusted proxy.
    let cfg = ServerConfig {
        trusted_proxies: vec!["127.0.0.0/8".parse().unwrap()],
        ..limits.clone()
    };
    let server = TestServer::start(cfg).await;
    let a = raw_ws(server.ws, "/v1/rendezvous", Some("203.0.113.1")).await;
    assert_eq!(http_status(&a), Some(101));
    let b = raw_ws(server.ws, "/v1/rendezvous", Some("203.0.113.2")).await;
    assert_eq!(
        http_status(&b),
        Some(101),
        "a different client IP is admitted"
    );
    let again = raw_ws(server.ws, "/v1/rendezvous", Some("203.0.113.1")).await;
    assert_eq!(
        http_status(&again),
        Some(503),
        "same client IP is over its limit"
    );
    // A spoofed entry to the left of the proxy's own does not help.
    let spoof = raw_ws(
        server.ws,
        "/v1/rendezvous",
        Some("198.51.100.77, 203.0.113.1"),
    )
    .await;
    assert_eq!(http_status(&spoof), Some(503));
    // Slots are released when connections close.
    drop(a);
    let mut admitted = false;
    for _ in 0..50 {
        if http_status(&raw_ws(server.ws, "/v1/rendezvous", Some("203.0.113.1")).await) == Some(101)
        {
            admitted = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(admitted, "slot was not released");
    drop(b);
    server.stop().await;

    // No trusted proxy: the header is ignored, everyone is 127.0.0.1.
    let server = TestServer::start(limits).await;
    let a = raw_ws(server.ws, "/v1/rendezvous", Some("203.0.113.1")).await;
    assert_eq!(http_status(&a), Some(101));
    let spoofed = raw_ws(server.ws, "/v1/rendezvous", Some("203.0.113.2")).await;
    assert_ne!(
        http_status(&spoofed),
        Some(101),
        "a spoofed X-Forwarded-For from an untrusted peer must not bypass the per-IP limit"
    );
    drop(a);
    server.stop().await;
}

type Control = Framed<WsStream<TcpStream>, LengthDelimitedCodec>;

/// Register over a raw WebSocket (with an X-Forwarded-For header).
async fn raw_register(addr: SocketAddr, xff: &str, id: &Identity) -> Control {
    let ws = raw_ws(addr, "/v1/rendezvous", Some(xff)).await.unwrap();
    let mut conn = Framed::new(WsStream::new(ws, None), control_codec());
    let challenge = match recv(&mut conn).await {
        ServerMsg::Hello { challenge, .. } => challenge,
        other => panic!("expected Hello, got {other:?}"),
    };
    send(
        &mut conn,
        &ClientMsg::Register {
            version: kr_proto::PROTOCOL_VERSION,
            public_key: id.public_key(),
            signature: id.sign_register_challenge(&challenge).to_vec(),
        },
    )
    .await;
    assert_eq!(
        recv(&mut conn).await,
        ServerMsg::Registered { id: id.peer_id() }
    );
    conn
}

async fn send(conn: &mut Control, msg: &ClientMsg) {
    conn.send(bytes::Bytes::from(kr_proto::encode(msg).unwrap()))
        .await
        .unwrap();
}

async fn recv(conn: &mut Control) -> ServerMsg {
    let frame = timeout(WAIT, conn.next())
        .await
        .expect("no server message")
        .expect("closed")
        .unwrap();
    kr_proto::decode(&frame).unwrap()
}

async fn connect_reason(conn: &mut Control, request_id: u32) -> ConnectFailure {
    let target = Identity::generate().unwrap().peer_id(); // offline
    send(conn, &ClientMsg::Connect { request_id, target }).await;
    match recv(conn).await {
        ServerMsg::ConnectFailed { reason, .. } => reason,
        other => panic!("expected ConnectFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn connect_rate_limit_uses_the_forwarded_client_ip() {
    let cfg = ServerConfig {
        trusted_proxies: vec!["127.0.0.1".parse().unwrap()],
        connect_rate: RateLimit {
            burst: 1,
            per_sec: 0.001,
        },
        ..ws_config()
    };
    let server = TestServer::start(cfg).await;
    let mut a = raw_register(server.ws, "203.0.113.10", &Identity::generate().unwrap()).await;
    let mut b = raw_register(server.ws, "203.0.113.11", &Identity::generate().unwrap()).await;
    assert_eq!(connect_reason(&mut a, 1).await, ConnectFailure::PeerOffline);
    assert_eq!(connect_reason(&mut a, 2).await, ConnectFailure::RateLimited);
    // Another client behind the same proxy has its own budget.
    assert_eq!(connect_reason(&mut b, 3).await, ConnectFailure::PeerOffline);
    server.stop().await;

    // Untrusted peer: different X-Forwarded-For values share one budget.
    let cfg = ServerConfig {
        connect_rate: RateLimit {
            burst: 1,
            per_sec: 0.001,
        },
        ..ws_config()
    };
    let server = TestServer::start(cfg).await;
    let mut a = raw_register(server.ws, "203.0.113.10", &Identity::generate().unwrap()).await;
    let mut b = raw_register(server.ws, "203.0.113.11", &Identity::generate().unwrap()).await;
    assert_eq!(connect_reason(&mut a, 1).await, ConnectFailure::PeerOffline);
    assert_eq!(connect_reason(&mut b, 2).await, ConnectFailure::RateLimited);
    server.stop().await;
}

#[tokio::test]
async fn server_pings_idle_websocket_connections() {
    let cfg = ServerConfig {
        ws_ping_interval: Duration::from_millis(100),
        ..ws_config()
    };
    let server = TestServer::start(cfg).await;
    let mut ws = raw_ws(server.ws, "/v1/rendezvous", None).await.unwrap();
    let started = Instant::now();
    let (mut pings, mut hello) = (0, false);
    while pings < 3 {
        let msg = timeout(WAIT, ws.next())
            .await
            .expect("no keep-alive ping")
            .expect("closed")
            .unwrap();
        match msg {
            Message::Ping(_) => pings += 1,
            Message::Binary(_) => hello = true, // the rendezvous Hello frame
            other => panic!("unexpected {other:?}"),
        }
    }
    assert!(hello, "Hello not received");
    assert!(started.elapsed() >= Duration::from_millis(250));
    server.stop().await;
}

#[tokio::test]
async fn frequent_pings_do_not_disturb_the_control_channel() {
    // Server pings every 50 ms (clients every 25 s): the control frames must
    // be unaffected by interleaved ping/pong frames.
    let cfg = ServerConfig {
        ws_ping_interval: Duration::from_millis(50),
        ..ws_config()
    };
    let server = TestServer::start(cfg).await;
    let viewer = online_client(&server.ws_url()).await;
    let mut host = online_client(&server.ws_url()).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(
        viewer.handle.status(),
        NetStatus::Online(viewer.identity.peer_id())
    );
    let offer = viewer
        .handle
        .connect(host.identity.peer_id())
        .await
        .unwrap();
    let incoming = next_incoming(&mut host.events).await;
    assert_eq!(offer.token, incoming.token);
    server.stop().await;
}

#[tokio::test]
async fn wrong_paths_and_unknown_tokens_are_refused() {
    let server = TestServer::start(ws_config()).await;
    // A base path the server does not serve: the upgrade gets 404.
    let identity = Arc::new(Identity::generate().unwrap());
    let (handle, mut events) = spawn_rendezvous_with(
        format!("ws://{}/nope", server.ws),
        identity,
        fast_client_config(),
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(!matches!(handle.status(), NetStatus::Online(_)));
    handle.shutdown();
    while events.try_recv().is_ok() {}

    // dial_relay with an unknown token over ws is closed by the relay.
    let relay = RelayAddr::websocket(format!("ws://{}/v1/relay", server.ws));
    let mut s = dial_relay(&relay, &[9u8; 16], RelayRole::Initiator)
        .await
        .unwrap();
    let mut buf = [0u8; 8];
    let n = timeout(WAIT, s.read(&mut buf)).await.expect("not closed");
    assert!(matches!(n, Ok(0) | Err(_)), "{n:?}");
    // An empty relay URL cannot be dialled directly.
    assert!(matches!(
        dial_relay(&RelayAddr::websocket(""), &[0; 16], RelayRole::Initiator).await,
        Err(NetError::InvalidAddress(_))
    ));
    server.stop().await;
}
