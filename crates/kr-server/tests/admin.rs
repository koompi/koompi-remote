//! Admin API tests: in-process kr-server with the plain HTTP/WebSocket
//! listener on localhost, raw HTTP requests, and real kr-net clients.

use std::collections::BTreeSet;
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use futures::{SinkExt, StreamExt};
use kr_net::{
    ConnectFailure, ErrorCode, Identity, IncomingOffer, NetError, NetStatus, PeerId, RelayRole,
    RendezvousConfig, RendezvousEvent, RendezvousHandle, dial_relay, spawn_rendezvous_with,
};
use kr_proto::rendezvous::{ClientMsg, ServerMsg};
use kr_server::{AdminToken, RateLimit, Server, ServerConfig};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_util::codec::{Framed, LengthDelimitedCodec};

const WAIT: Duration = Duration::from_secs(10);
const TOKEN: &str = "kr-admin-test-token-0123456789abcdef";

fn init_tracing() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_test_writer()
        .try_init();
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

/// Plain ws listener, no limits in the way, no admin token.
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

/// [`ws_config`] with the admin API on.
fn admin_config() -> ServerConfig {
    ServerConfig {
        admin_token: Some(AdminToken::new(TOKEN).unwrap()),
        ..ws_config()
    }
}

struct TestServer {
    rendezvous: SocketAddr,
    ws: SocketAddr,
    task: JoinHandle<()>,
}

impl TestServer {
    async fn start(cfg: ServerConfig) -> Self {
        init_tracing();
        let server = Server::bind(cfg).await.expect("bind");
        let rendezvous = server.rendezvous_addr();
        let ws = server.ws_addr().expect("ws listener");
        let task = tokio::spawn(server.run());
        Self {
            rendezvous,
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

// ---- HTTP ----------------------------------------------------------------------

#[derive(Debug)]
struct Reply {
    raw: String,
    status: u16,
    head: String,
    body: String,
}

impl Reply {
    fn header(&self, name: &str) -> Option<&str> {
        self.head.lines().skip(1).find_map(|line| {
            let (n, v) = line.split_once(':')?;
            n.eq_ignore_ascii_case(name).then(|| v.trim())
        })
    }

    fn json(&self) -> Value {
        serde_json::from_str(&self.body).unwrap_or_else(|e| panic!("not JSON ({e}): {}", self.raw))
    }

    /// Status and JSON body, checking the headers every admin response carries.
    fn admin(&self) -> (u16, Value) {
        assert_eq!(
            self.header("content-type"),
            Some("application/json"),
            "{}",
            self.raw
        );
        assert_eq!(
            self.header("cache-control"),
            Some("no-store"),
            "{}",
            self.raw
        );
        (self.status, self.json())
    }
}

/// Send a raw request and read the whole response (the server closes).
/// A connection refused by the limits reads as status 0.
async fn http(addr: SocketAddr, request: &str) -> Reply {
    let mut s = TcpStream::connect(addr).await.unwrap();
    let _ = s.write_all(request.as_bytes()).await;
    let mut out = Vec::new();
    let _ = timeout(WAIT, s.read_to_end(&mut out))
        .await
        .expect("no response");
    let raw = String::from_utf8_lossy(&out).into_owned();
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((&raw, ""));
    let status = head
        .split(' ')
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    Reply {
        status,
        head: head.to_owned(),
        body: body.to_owned(),
        raw: raw.clone(),
    }
}

/// `method path` with an optional bearer token and extra header lines.
async fn request(
    addr: SocketAddr,
    method: &str,
    path: &str,
    token: Option<&str>,
    extra: &str,
) -> Reply {
    let auth = token
        .map(|t| format!("Authorization: Bearer {t}\r\n"))
        .unwrap_or_default();
    http(
        addr,
        &format!("{method} {path} HTTP/1.1\r\nHost: x\r\n{auth}{extra}\r\n"),
    )
    .await
}

async fn admin_get(addr: SocketAddr, path: &str) -> (u16, Value) {
    request(addr, "GET", path, Some(TOKEN), "").await.admin()
}

async fn stats(addr: SocketAddr) -> Value {
    let (status, body) = admin_get(addr, "/v1/admin/stats").await;
    assert_eq!(status, 200, "{body}");
    body
}

/// Poll the stats until `pred` holds.
async fn stats_until(addr: SocketAddr, what: &str, pred: impl Fn(&Value) -> bool) -> Value {
    let started = Instant::now();
    loop {
        let s = stats(addr).await;
        if pred(&s) {
            return s;
        }
        assert!(started.elapsed() < WAIT, "stats never got {what}: {s}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

fn keys(v: &Value) -> BTreeSet<&str> {
    v.as_object()
        .expect("object")
        .keys()
        .map(String::as_str)
        .collect()
}

// ---- clients -------------------------------------------------------------------

struct Client {
    identity: Arc<Identity>,
    handle: RendezvousHandle,
    events: mpsc::Receiver<RendezvousEvent>,
}

/// A kr-net client registered at `server` (`host:port` or `ws://...`).
async fn online_client(server: &str) -> Client {
    let identity = Arc::new(Identity::generate().unwrap());
    let cfg = RendezvousConfig {
        backoff_min: Duration::from_millis(50),
        backoff_max: Duration::from_millis(400),
        ..RendezvousConfig::default()
    };
    let (handle, events) = spawn_rendezvous_with(server.to_string(), identity.clone(), cfg);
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

type Raw = Framed<TcpStream, LengthDelimitedCodec>;

/// Register `id` over raw TCP; returns the connection and the server's reply.
async fn raw_register(addr: SocketAddr, id: &Identity) -> (Raw, ServerMsg) {
    let stream = TcpStream::connect(addr).await.unwrap();
    let mut c = Framed::new(stream, kr_net::framing::control_codec());
    let hello = timeout(WAIT, c.next()).await.unwrap().unwrap().unwrap();
    let challenge = match kr_proto::decode::<ServerMsg>(&hello).unwrap() {
        ServerMsg::Hello { challenge, .. } => challenge,
        other => panic!("expected Hello, got {other:?}"),
    };
    let register = ClientMsg::Register {
        version: kr_proto::PROTOCOL_VERSION,
        public_key: id.public_key(),
        signature: id.sign_register_challenge(&challenge).to_vec(),
    };
    c.send(Bytes::from(kr_proto::encode(&register).unwrap()))
        .await
        .unwrap();
    let frame = timeout(WAIT, c.next()).await.unwrap().unwrap().unwrap();
    (c, kr_proto::decode(&frame).unwrap())
}

async fn expect_register_refused(addr: SocketAddr, id: &Identity) {
    let (_c, msg) = raw_register(addr, id).await;
    match msg {
        ServerMsg::Error { code, .. } => assert_eq!(code, ErrorCode::IdConflict),
        other => panic!("expected IdConflict, got {other:?}"),
    }
}

/// Every key maps to this ID, so two keys compete for it.
fn colliding_id(_: &[u8; 32]) -> PeerId {
    PeerId::new(424_242_424).unwrap()
}

/// The short fingerprint the admin API shows: the start of the app's fingerprint.
fn short_fingerprint(id: &Identity) -> String {
    kr_net::fingerprint_of(&id.public_key()).replace(' ', "")[..8].to_ascii_lowercase()
}

fn log_lines(dir: &Path) -> usize {
    std::fs::read_to_string(dir.join(kr_server::bindings::BINDINGS_FILE))
        .unwrap()
        .lines()
        .count()
}

// ---- tests ---------------------------------------------------------------------

#[tokio::test]
async fn admin_paths_are_404_without_a_token() {
    let server = TestServer::start(ws_config()).await;
    let unknown = request(server.ws, "GET", "/nope", None, "").await;
    assert!(
        unknown.raw.starts_with("HTTP/1.1 404 Not Found\r\n"),
        "{}",
        unknown.raw
    );
    for (method, path) in [
        ("GET", "/v1/admin/stats"),
        ("GET", "/v1/admin/ids/123456789"),
        ("DELETE", "/v1/admin/ids/123456789"),
        ("GET", "/v1/admin"),
        ("GET", "/v1/admin/nope"),
    ] {
        for token in [None, Some(TOKEN)] {
            let r = request(server.ws, method, path, token, "").await;
            assert_eq!(
                r.raw, unknown.raw,
                "{method} {path} must look like any unknown path"
            );
        }
    }
    server.stop().await;
}

#[tokio::test]
async fn admin_requests_need_the_bearer_token() {
    let server = TestServer::start(admin_config()).await;
    let addr = server.ws;
    let unauthorized = json!({ "error": "unauthorized" });

    let r = request(addr, "GET", "/v1/admin/stats", None, "").await;
    assert_eq!(r.admin(), (401, unauthorized.clone()));
    assert_eq!(r.body, r#"{"error":"unauthorized"}"#);
    assert_eq!(r.header("www-authenticate"), Some("Bearer"));

    let mut wrong = TOKEN.to_owned();
    wrong.replace_range(TOKEN.len() - 1.., "X");
    let longer = format!("{TOKEN}0");
    for token in [&wrong, &TOKEN[..TOKEN.len() - 1], &longer, ""] {
        let r = request(addr, "GET", "/v1/admin/stats", Some(token), "").await;
        assert_eq!(r.admin(), (401, unauthorized.clone()), "token {token:?}");
    }
    for header in [
        format!("Authorization: Basic {TOKEN}\r\n"),
        format!("Authorization: {TOKEN}\r\n"),
        format!("Authorization: Bearer {TOKEN}\r\nAuthorization: Bearer {TOKEN}\r\n"),
    ] {
        let r = request(addr, "GET", "/v1/admin/stats", None, &header).await;
        assert_eq!(r.admin(), (401, unauthorized.clone()), "{header:?}");
    }
    // Checked before anything else: no route or ID validation leaks out.
    for (method, path) in [
        ("DELETE", "/v1/admin/ids/123456789"),
        ("GET", "/v1/admin/ids/abc"),
        ("GET", "/v1/admin/nope"),
        ("POST", "/v1/admin/stats"),
    ] {
        let r = request(addr, method, path, Some(&wrong), "").await;
        assert_eq!(r.admin(), (401, unauthorized.clone()), "{method} {path}");
    }

    // The right token (scheme is case-insensitive).
    let r = request(
        addr,
        "GET",
        "/v1/admin/stats",
        None,
        &format!("authorization: bearer {TOKEN}\r\n"),
    )
    .await;
    assert_eq!(r.admin().0, 200, "{}", r.raw);
    assert_eq!(
        admin_get(addr, "/v1/admin/nope").await,
        (404, json!({ "error": "not_found" }))
    );
    assert_eq!(
        admin_get(addr, "/v1/admin").await,
        (404, json!({ "error": "not_found" }))
    );
    let r = request(addr, "POST", "/v1/admin/stats", Some(TOKEN), "").await;
    assert_eq!(r.admin(), (405, json!({ "error": "method_not_allowed" })));

    // The rest of the listener is unchanged.
    let r = request(addr, "GET", "/health", None, "").await;
    assert!(
        r.raw.starts_with("HTTP/1.1 200 OK\r\n") && r.body == "ok",
        "{}",
        r.raw
    );
    server.stop().await;
}

#[tokio::test]
async fn bad_ids_are_400() {
    let server = TestServer::start(admin_config()).await;
    for id in [
        "12345678",
        "1234567890",
        "12345678a",
        "abcdefghi",
        "",
        "123456789/x",
        "%31%32%33%34%35%36%37%38%39",
        "-12345678",
    ] {
        for method in ["GET", "DELETE"] {
            let path = format!("/v1/admin/ids/{id}");
            let r = request(server.ws, method, &path, Some(TOKEN), "").await;
            assert_eq!(
                r.admin(),
                (400, json!({ "error": "bad_id" })),
                "{method} {path}"
            );
        }
    }
    // Nine digits that can never be an ID are simply not bound.
    assert_eq!(
        admin_get(server.ws, "/v1/admin/ids/012345678").await,
        (
            200,
            json!({ "id": "012345678", "bound": false, "online": false, "seen": null, "key": null })
        )
    );
    let r = request(
        server.ws,
        "DELETE",
        "/v1/admin/ids/012345678",
        Some(TOKEN),
        "",
    )
    .await;
    assert_eq!(r.admin(), (404, json!({ "error": "not_bound" })));
    server.stop().await;
}

#[tokio::test]
async fn stats_count_peers_connects_and_relayed_bytes() {
    let cfg = ServerConfig {
        max_pending_per_pair: 1,
        ..admin_config()
    };
    let before = now_ms();
    let server = TestServer::start(cfg).await;
    let after = now_ms();
    let addr = server.ws;

    let s = stats(addr).await;
    assert_eq!(
        keys(&s),
        BTreeSet::from([
            "version",
            "started_at",
            "online",
            "sockets",
            "relays_active",
            "relays_total",
            "relay_bytes_total",
            "connects_total",
            "refused",
            "bindings",
        ])
    );
    assert_eq!(
        keys(&s["refused"]),
        BTreeSet::from([
            "rate_limited",
            "id_conflict",
            "server_full",
            "target_offline"
        ])
    );
    assert_eq!(s["version"], env!("CARGO_PKG_VERSION"));
    let started_at = s["started_at"].as_u64().unwrap();
    assert!((before..=after).contains(&started_at), "{started_at}");
    let zeros = json!({
        "version": env!("CARGO_PKG_VERSION"),
        "started_at": started_at,
        "online": 0, "sockets": 0, "relays_active": 0, "relays_total": 0,
        "relay_bytes_total": 0, "connects_total": 0,
        "refused": { "rate_limited": 0, "id_conflict": 0, "server_full": 0, "target_offline": 0 },
        "bindings": 0
    });
    assert_eq!(s, zeros);

    // Two devices, one on WebSocket and one on TCP.
    let viewer = online_client(&server.ws_url()).await;
    let mut host = online_client(&server.rendezvous.to_string()).await;
    let s = stats_until(addr, "2 online", |s| s["online"] == 2).await;
    assert_eq!(
        (s["sockets"].as_u64(), s["bindings"].as_u64()),
        (Some(2), Some(2))
    );

    // A Connect to an ID nobody holds.
    let mut nobody = PeerId::new(111_111_111).unwrap();
    if [viewer.identity.peer_id(), host.identity.peer_id()].contains(&nobody) {
        nobody = PeerId::new(222_222_222).unwrap();
    }
    assert!(matches!(
        viewer.handle.connect(nobody).await,
        Err(NetError::ConnectFailed(ConnectFailure::PeerOffline))
    ));

    // A brokered connect, then a second one refused by the pending-connect limit.
    let offer = viewer
        .handle
        .connect(host.identity.peer_id())
        .await
        .expect("connect");
    let incoming = next_incoming(&mut host.events).await;
    assert!(matches!(
        viewer.handle.connect(host.identity.peer_id()).await,
        Err(NetError::ConnectFailed(ConnectFailure::RateLimited))
    ));
    let s = stats(addr).await;
    assert_eq!(s["connects_total"], 1);
    assert_eq!(
        s["refused"],
        json!({ "rate_limited": 1, "id_conflict": 0, "server_full": 0, "target_offline": 1 })
    );
    assert_eq!(s["relays_total"], 0);

    // A relayed session (viewer side over WebSocket, host side over TCP).
    let mut a = dial_relay(&offer.relay, &offer.token, RelayRole::Initiator)
        .await
        .unwrap();
    let mut b = dial_relay(&incoming.relay, &incoming.token, RelayRole::Responder)
        .await
        .unwrap();
    assert!(a.is_websocket() && !b.is_websocket());
    let (up, down) = (300_000usize, 70_000usize);
    let data = vec![0x5au8; up];
    let writer = tokio::spawn(async move {
        a.write_all(&data).await.unwrap();
        a.flush().await.unwrap();
        a
    });
    let mut got = vec![0u8; up];
    timeout(WAIT, b.read_exact(&mut got))
        .await
        .unwrap()
        .unwrap();
    b.write_all(&vec![0xa5u8; down]).await.unwrap();
    b.flush().await.unwrap();
    let mut a = writer.await.unwrap();
    let mut back = vec![0u8; down];
    timeout(WAIT, a.read_exact(&mut back))
        .await
        .unwrap()
        .unwrap();

    let s = stats(addr).await;
    assert_eq!(s["relays_total"], 1);
    assert_eq!(s["relays_active"], 1);
    assert_eq!(s["relay_bytes_total"], (up + down) as u64);
    assert_eq!(s["sockets"], 4, "2 control + 2 relay sockets: {s}");

    // Session over: the gauges go back down, the totals stay.
    drop(a);
    drop(b);
    let s = stats_until(addr, "relay closed", |s| {
        s["relays_active"] == 0 && s["sockets"] == 2
    })
    .await;
    assert_eq!(s["relays_total"], 1);
    assert_eq!(s["relay_bytes_total"], (up + down) as u64);
    assert_eq!(s["online"], 2);
    // Counts only: no IDs or addresses anywhere in the response.
    let body = request(addr, "GET", "/v1/admin/stats", Some(TOKEN), "")
        .await
        .body;
    for secret in [
        viewer.identity.peer_id().to_string(),
        host.identity.peer_id().to_string(),
        "127.0.0.1".to_owned(),
    ] {
        assert!(!body.contains(&secret), "{body}");
    }

    viewer.handle.shutdown();
    host.handle.shutdown();
    stats_until(addr, "0 online", |s| s["online"] == 0 && s["sockets"] == 0).await;
    server.stop().await;
}

#[tokio::test]
async fn global_cap_refusals_are_counted_as_server_full() {
    let cfg = ServerConfig {
        max_connections: 2,
        ..admin_config()
    };
    let server = TestServer::start(cfg).await;
    // Fill the cap with two raw rendezvous connections (they get Hello).
    let mut held = Vec::new();
    for _ in 0..2 {
        let stream = TcpStream::connect(server.rendezvous).await.unwrap();
        let mut c = Framed::new(stream, kr_net::framing::control_codec());
        timeout(WAIT, c.next()).await.unwrap().unwrap().unwrap();
        held.push(c);
    }
    // The next one is refused: closed without a Hello.
    let stream = TcpStream::connect(server.rendezvous).await.unwrap();
    let mut c = Framed::new(stream, kr_net::framing::control_codec());
    assert!(timeout(WAIT, c.next()).await.unwrap().is_none());
    // Free a slot for the admin's own request.
    held.pop();
    let started = Instant::now();
    let s = loop {
        let r = request(server.ws, "GET", "/v1/admin/stats", Some(TOKEN), "").await;
        if r.status == 200 {
            break r.json();
        }
        assert!(started.elapsed() < WAIT, "slot never freed");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert!(s["refused"]["server_full"].as_u64().unwrap() >= 1, "{s}");
    assert_eq!(s["refused"]["rate_limited"], 0, "{s}");
    assert_eq!(s["sockets"], 1, "{s}");
    server.stop().await;
}

#[tokio::test]
async fn admin_requests_share_the_per_ip_connection_limits() {
    // Behind the (trusted) proxy, requests are limited by the forwarded client IP.
    let cfg = ServerConfig {
        trusted_proxies: vec!["127.0.0.1".parse().unwrap()],
        conn_rate: RateLimit {
            burst: 2,
            per_sec: 0.001,
        },
        ..admin_config()
    };
    let server = TestServer::start(cfg).await;
    let flood = "X-Forwarded-For: 203.0.113.5\r\n";
    for _ in 0..2 {
        let r = request(
            server.ws,
            "GET",
            "/v1/admin/stats",
            Some("not-the-token"),
            flood,
        )
        .await;
        assert_eq!(r.status, 401, "{}", r.raw);
    }
    // Bad tokens are not free: this client is now over its connection rate.
    let r = request(server.ws, "GET", "/v1/admin/stats", Some(TOKEN), flood).await;
    assert_eq!(r.admin(), (503, json!({ "error": "busy" })));
    // The admin, from another address, is not starved.
    let r = request(
        server.ws,
        "GET",
        "/v1/admin/stats",
        Some(TOKEN),
        "X-Forwarded-For: 203.0.113.6\r\n",
    )
    .await;
    let (status, s) = r.admin();
    assert_eq!(status, 200);
    assert_eq!(s["refused"]["rate_limited"], 1, "{s}");
    server.stop().await;
}

#[tokio::test]
async fn id_lookup_release_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = || ServerConfig {
        data_dir: Some(dir.path().to_path_buf()),
        id_for_key: colliding_id,
        ..admin_config()
    };
    let (owner, newcomer) = (Identity::generate().unwrap(), Identity::generate().unwrap());
    let path = "/v1/admin/ids/424242424";
    let unbound =
        json!({ "id": "424242424", "bound": false, "online": false, "seen": null, "key": null });

    let server = TestServer::start(cfg()).await;
    let r = request(server.ws, "GET", path, Some(TOKEN), "").await;
    assert_eq!(r.admin(), (200, unbound.clone()));
    assert_eq!(
        r.body,
        r#"{"id":"424242424","bound":false,"online":false,"seen":null,"key":null}"#
    );
    assert_eq!(
        request(server.ws, "DELETE", path, Some(TOKEN), "")
            .await
            .admin(),
        (404, json!({ "error": "not_bound" }))
    );

    // The owner registers: bound and online.
    let t0 = now_ms();
    let (owner_conn, msg) = raw_register(server.rendezvous, &owner).await;
    assert_eq!(
        msg,
        ServerMsg::Registered {
            id: colliding_id(&[0; 32])
        }
    );
    let (status, body) = admin_get(server.ws, path).await;
    assert_eq!(status, 200);
    let seen = body["seen"].as_u64().expect("seen");
    assert!((t0..=now_ms()).contains(&seen), "{body}");
    assert_eq!(
        body,
        json!({ "id": "424242424", "bound": true, "online": true, "seen": seen,
                "key": short_fingerprint(&owner) })
    );
    assert_ne!(short_fingerprint(&owner), short_fingerprint(&newcomer));

    // Never kick a connected device.
    assert_eq!(
        request(server.ws, "DELETE", path, Some(TOKEN), "")
            .await
            .admin(),
        (409, json!({ "error": "online" }))
    );
    assert_eq!(admin_get(server.ws, path).await.1["bound"], true);
    // Another key is refused, and counted.
    expect_register_refused(server.rendezvous, &newcomer).await;
    assert_eq!(stats(server.ws).await["refused"]["id_conflict"], 1);

    // Owner goes offline: still bound (that is the lock-out this API fixes).
    drop(owner_conn);
    let started = Instant::now();
    let body = loop {
        let (_, body) = admin_get(server.ws, path).await;
        if body["online"] == false {
            break body;
        }
        assert!(started.elapsed() < WAIT, "owner never went offline: {body}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    };
    assert_eq!(body["bound"], true);
    assert_eq!(body["key"], short_fingerprint(&owner));
    assert!(body["seen"].as_u64().unwrap() >= seen);
    expect_register_refused(server.rendezvous, &newcomer).await;

    // Release it.
    let r = request(server.ws, "DELETE", path, Some(TOKEN), "").await;
    assert_eq!(r.status, 204, "{}", r.raw);
    assert_eq!(r.body, "");
    assert_eq!(r.header("content-type"), Some("application/json"));
    assert_eq!(r.header("cache-control"), Some("no-store"));
    assert_eq!(
        request(server.ws, "DELETE", path, Some(TOKEN), "")
            .await
            .admin(),
        (404, json!({ "error": "not_bound" }))
    );
    assert_eq!(admin_get(server.ws, path).await, (200, unbound.clone()));
    assert_eq!(stats(server.ws).await["bindings"], 0);
    server.stop().await;

    // The release survives a restart (the tombstone is honoured on load,
    // and start-up compaction drops it with the record it cancelled)...
    let server = TestServer::start(cfg()).await;
    assert_eq!(admin_get(server.ws, path).await, (200, unbound.clone()));
    assert_eq!(log_lines(dir.path()), 0);
    // ...and a different key can now take the ID.
    let (newcomer_conn, msg) = raw_register(server.rendezvous, &newcomer).await;
    assert_eq!(
        msg,
        ServerMsg::Registered {
            id: colliding_id(&[0; 32])
        }
    );
    let (_, body) = admin_get(server.ws, path).await;
    assert_eq!(body["bound"], true);
    assert_eq!(body["online"], true);
    assert_eq!(body["key"], short_fingerprint(&newcomer));
    drop(newcomer_conn);
    server.stop().await;

    // The new owner keeps it across a restart; the old key is now the one refused.
    let server = TestServer::start(cfg()).await;
    assert_eq!(
        admin_get(server.ws, path).await.1["key"],
        short_fingerprint(&newcomer)
    );
    expect_register_refused(server.rendezvous, &owner).await;
    server.stop().await;
}

#[tokio::test]
async fn lookup_reports_a_websocket_device_online() {
    let server = TestServer::start(admin_config()).await;
    let device = online_client(&server.ws_url()).await;
    let id = device.identity.peer_id();
    let (status, body) = admin_get(server.ws, &format!("/v1/admin/ids/{id}")).await;
    assert_eq!(status, 200);
    assert_eq!(body["id"], id.to_string());
    assert_eq!(body["bound"], true);
    assert_eq!(body["online"], true);
    assert_eq!(body["key"], short_fingerprint(&device.identity));
    let r = request(
        server.ws,
        "DELETE",
        &format!("/v1/admin/ids/{id}"),
        Some(TOKEN),
        "",
    )
    .await;
    assert_eq!(r.admin(), (409, json!({ "error": "online" })));
    // Without a data dir the release is in memory only, but works the same.
    device.handle.shutdown();
    let started = Instant::now();
    loop {
        let r = request(
            server.ws,
            "DELETE",
            &format!("/v1/admin/ids/{id}"),
            Some(TOKEN),
            "",
        )
        .await;
        if r.status == 204 {
            break;
        }
        assert_eq!(r.admin(), (409, json!({ "error": "online" })));
        assert!(started.elapsed() < WAIT, "device never went offline");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(
        admin_get(server.ws, &format!("/v1/admin/ids/{id}")).await.1["bound"],
        false
    );
    server.stop().await;
}
