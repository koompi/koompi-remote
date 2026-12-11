//! End-to-end tests: in-process kr-server on ephemeral ports + real kr-net clients.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use futures::{SinkExt, StreamExt};
use kr_net::{
    ChannelRole, ConnectFailure, ErrorCode, Identity, IncomingOffer, NetError, NetStatus, PeerId,
    RelayAddr, RelayRole, RendezvousConfig, RendezvousEvent, RendezvousHandle, SessionMsg,
    Transport, dial_relay, establish_channel, open_host_channel, open_viewer_channel,
    spawn_rendezvous_with,
};
use kr_proto::rendezvous::{ClientMsg, RelayHello, ServerMsg};
use kr_proto::session::{
    AuthMode, AuthResult, ClipboardData, DisplayInfo, FrameRect, InputEvent, PeerInfo, Permissions,
    VideoCodec, VideoFrame,
};
use kr_server::{RateLimit, Server, ServerConfig};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tokio_util::codec::Framed;

const WAIT: Duration = Duration::from_secs(10);

fn init_tracing() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_test_writer()
        .try_init();
}

fn test_config() -> ServerConfig {
    ServerConfig {
        rendezvous_addr: "127.0.0.1:0".parse().unwrap(),
        relay_addr: "127.0.0.1:0".parse().unwrap(),
        conn_rate: RateLimit::UNLIMITED,
        connect_rate: RateLimit::UNLIMITED,
        ..ServerConfig::default()
    }
}

struct TestServer {
    rendezvous: SocketAddr,
    relay: SocketAddr,
    task: JoinHandle<()>,
}

impl TestServer {
    async fn start(cfg: ServerConfig) -> Self {
        init_tracing();
        let server = Server::bind(cfg).await.expect("bind");
        let (rendezvous, relay) = (server.rendezvous_addr(), server.relay_addr());
        let task = tokio::spawn(server.run());
        Self {
            rendezvous,
            relay,
            task,
        }
    }

    async fn stop(self) -> (SocketAddr, SocketAddr) {
        self.task.abort();
        let _ = self.task.await;
        (self.rendezvous, self.relay)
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

async fn wait_status(handle: &RendezvousHandle, pred: impl FnMut(&NetStatus) -> bool) -> NetStatus {
    let mut watch = handle.status_watch();
    let status = timeout(WAIT, watch.wait_for(pred))
        .await
        .expect("status wait timed out")
        .expect("client gone");
    *status
}

async fn online_client(server: SocketAddr) -> Client {
    let identity = Arc::new(Identity::generate().unwrap());
    let (handle, events) =
        spawn_rendezvous_with(server.to_string(), identity.clone(), fast_client_config());
    let status = wait_status(&handle, |s| matches!(s, NetStatus::Online(_))).await;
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
            match events.recv().await.expect("event stream ended") {
                RendezvousEvent::Incoming(offer) => return offer,
                _ => continue,
            }
        }
    })
    .await
    .expect("no Incoming event")
}

fn video_frame(seq: u64, bytes: usize) -> SessionMsg {
    // Split the payload over several rects like a real keyframe.
    let per_rect = bytes / 4;
    let rects = (0..4u32)
        .map(|i| FrameRect {
            x: i * 960,
            y: 0,
            w: 960,
            h: 2160,
            data: (0..per_rect)
                .map(|j| ((j as u64 * 7 + seq + u64::from(i)) % 256) as u8)
                .collect(),
        })
        .collect();
    SessionMsg::VideoFrame(VideoFrame {
        seq,
        display: 0,
        width: 3840,
        height: 2160,
        codec: VideoCodec::Jpeg,
        keyframe: seq == 0,
        captured_ms: 1_700_000_000_000 + seq,
        rects,
        cursor: Some((100, 200)),
        cursor_in_frame: false,
    })
}

fn peer_info(name: &str) -> PeerInfo {
    PeerInfo {
        display_name: name.into(),
        os: "test".into(),
        app_version: "0.0.0".into(),
    }
}

#[tokio::test]
async fn full_session_with_multi_megabyte_messages_both_ways() {
    let server = TestServer::start(test_config()).await;
    let viewer = online_client(server.rendezvous).await;
    let mut host = online_client(server.rendezvous).await;

    let offer = viewer
        .handle
        .connect(host.identity.peer_id())
        .await
        .expect("connect");
    assert_eq!(offer.target, host.identity.peer_id());
    assert_eq!(offer.target_public_key, host.identity.public_key());
    assert_eq!(
        offer.relay,
        RelayAddr::tcp("127.0.0.1", server.relay.port()),
        "empty relay host resolves to the rendezvous IP"
    );

    let incoming = next_incoming(&mut host.events).await;
    assert_eq!(incoming.from, viewer.identity.peer_id());
    assert_eq!(incoming.from_public_key, viewer.identity.public_key());
    assert_eq!(incoming.token, offer.token);

    let (vc, hc) = tokio::join!(
        open_viewer_channel(&offer, &viewer.identity),
        open_host_channel(&incoming, &host.identity)
    );
    let (vc, hc) = (vc.expect("viewer channel"), hc.expect("host channel"));
    assert_eq!(vc.peer_public_key(), host.identity.public_key());
    assert_eq!(hc.peer_public_key(), viewer.identity.public_key());
    assert_eq!(hc.peer_id(), viewer.identity.peer_id());
    let (vtx, mut vrx) = vc.split();
    let (htx, mut hrx) = hc.split();

    // Viewer -> host: hello, auth, a 5 MiB clipboard image, then input from
    // several concurrent producers (cloned senders).
    let big_clip = SessionMsg::Clipboard(ClipboardData::ImagePng(
        (0..5 * 1024 * 1024).map(|i| (i % 253) as u8).collect(),
    ));
    let viewer_script = vec![
        SessionMsg::ViewerHello(peer_info("viewer")),
        SessionMsg::AuthRequest {
            password: Some("hunter2".into()),
            requested: Permissions::FULL,
        },
        big_clip.clone(),
    ];
    // Host -> viewer: hello, auth result, display list, then 5+ MB video frames.
    let host_script = vec![
        SessionMsg::HostHello {
            info: peer_info("host"),
            auth: AuthMode::PasswordOrInteractive,
        },
        SessionMsg::AuthResult(AuthResult::Accepted {
            granted: Permissions::FULL,
        }),
        SessionMsg::DisplayList {
            displays: vec![DisplayInfo {
                index: 0,
                name: "Main".into(),
                width: 3840,
                height: 2160,
                scale_milli: 2000,
                primary: true,
            }],
            active: 0,
        },
        video_frame(0, 6 * 1024 * 1024),
        video_frame(1, 64 * 1024),
        video_frame(2, 5 * 1024 * 1024 + 12_345),
    ];

    let host_sender = tokio::spawn({
        let htx = htx.clone();
        let script = host_script.clone();
        async move {
            for m in &script {
                htx.send(m).await.expect("host send");
            }
        }
    });
    let viewer_sender = tokio::spawn({
        let vtx = vtx.clone();
        let script = viewer_script.clone();
        async move {
            for m in &script {
                vtx.send(m).await.expect("viewer send");
            }
            // Concurrent producers.
            let mut tasks = Vec::new();
            for p in 0..4u32 {
                let tx = vtx.clone();
                tasks.push(tokio::spawn(async move {
                    for i in 0..25u32 {
                        let ev = InputEvent::MouseMove {
                            x: p as f32,
                            y: i as f32,
                        };
                        tx.send(&SessionMsg::Input(ev)).await.expect("input send");
                    }
                }));
            }
            for t in tasks {
                t.await.unwrap();
            }
        }
    });

    // Host receives the viewer's script in order, then 100 input events with
    // per-producer ordering preserved.
    let host_receiver = tokio::spawn(async move {
        for expected in &viewer_script {
            let got = timeout(WAIT, hrx.recv())
                .await
                .expect("host recv timeout")
                .expect("host recv");
            assert_eq!(got.as_ref(), Some(expected));
        }
        let mut next = [0u32; 4];
        for _ in 0..100 {
            match timeout(WAIT, hrx.recv()).await.unwrap().unwrap() {
                Some(SessionMsg::Input(InputEvent::MouseMove { x, y })) => {
                    let p = x as usize;
                    assert_eq!(y as u32, next[p], "per-producer order preserved");
                    next[p] += 1;
                }
                other => panic!("unexpected message {other:?}"),
            }
        }
        assert_eq!(next, [25; 4]);
        hrx
    });
    for expected in &host_script {
        let got = timeout(WAIT, vrx.recv())
            .await
            .expect("viewer recv timeout")
            .expect("viewer recv");
        assert_eq!(got.as_ref(), Some(expected));
    }
    host_sender.await.unwrap();
    viewer_sender.await.unwrap();
    let mut hrx = host_receiver.await.unwrap();

    // Orderly close: viewer says goodbye and drops its sender => host sees Close then EOF.
    vtx.send(&SessionMsg::Close {
        reason: kr_proto::session::CloseReason::UserClosed,
    })
    .await
    .unwrap();
    drop(vtx);
    assert!(matches!(
        hrx.recv().await.unwrap(),
        Some(SessionMsg::Close { .. })
    ));
    assert!(timeout(WAIT, hrx.recv()).await.unwrap().unwrap().is_none());
    drop(htx);
    assert!(timeout(WAIT, vrx.recv()).await.unwrap().unwrap().is_none());

    server.stop().await;
}

#[tokio::test]
async fn offline_target_and_self_connect_are_reported() {
    let server = TestServer::start(test_config()).await;
    let viewer = online_client(server.rendezvous).await;

    let nobody = PeerId::new(111_111_111).unwrap();
    let nobody = if nobody == viewer.identity.peer_id() {
        PeerId::new(222_222_222).unwrap()
    } else {
        nobody
    };
    match viewer.handle.connect(nobody).await {
        Err(NetError::ConnectFailed(ConnectFailure::PeerOffline)) => {}
        other => panic!("expected PeerOffline, got {other:?}"),
    }
    match viewer.handle.connect(viewer.identity.peer_id()).await {
        Err(NetError::ConnectFailed(ConnectFailure::SelfConnect)) => {}
        other => panic!("expected SelfConnect, got {other:?}"),
    }
    // A host that went away is offline too.
    let host = online_client(server.rendezvous).await;
    let host_id = host.identity.peer_id();
    host.handle.shutdown();
    wait_status(&host.handle, |s| *s == NetStatus::Offline).await;
    let deadline = Instant::now() + WAIT;
    loop {
        match viewer.handle.connect(host_id).await {
            Err(NetError::ConnectFailed(ConnectFailure::PeerOffline)) => break,
            Ok(_) if Instant::now() < deadline => {
                tokio::time::sleep(Duration::from_millis(20)).await
            }
            other => panic!("expected PeerOffline after host shutdown, got {other:?}"),
        }
    }
    server.stop().await;
}

#[tokio::test]
async fn mitm_wrong_expected_key_is_rejected() {
    let server = TestServer::start(test_config()).await;
    let viewer = online_client(server.rendezvous).await;
    let mut host = online_client(server.rendezvous).await;

    let offer = viewer
        .handle
        .connect(host.identity.peer_id())
        .await
        .unwrap();
    let mut incoming = next_incoming(&mut host.events).await;
    // Host is told to expect some other key: the real viewer's proof must fail.
    incoming.from_public_key = Identity::generate().unwrap().public_key();

    let (vc, hc) = tokio::join!(
        open_viewer_channel(&offer, &viewer.identity),
        open_host_channel(&incoming, &host.identity)
    );
    assert!(
        matches!(hc, Err(NetError::IdentityMismatch)),
        "host must reject: {hc:?}"
    );
    // The viewer may complete its half, but the host aborted, so no session data ever arrives.
    if let Ok(mut vc) = vc {
        let r = timeout(WAIT, vc.recv())
            .await
            .expect("viewer recv should end");
        assert!(
            !matches!(r, Ok(Some(_))),
            "viewer must not receive session data: {r:?}"
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn mitm_impostor_with_stolen_token_is_rejected() {
    let server = TestServer::start(test_config()).await;
    let viewer = online_client(server.rendezvous).await;
    let mut host = online_client(server.rendezvous).await;

    let offer = viewer
        .handle
        .connect(host.identity.peer_id())
        .await
        .unwrap();
    let incoming = next_incoming(&mut host.events).await;

    // Mallory learned the token and answers as the Responder before the host does.
    let mallory = Identity::generate().unwrap();
    let viewer_key = viewer.identity.public_key();
    let token = offer.token;
    let relay = offer.relay.clone();
    let impostor = tokio::spawn(async move {
        let stream = dial_relay(&relay, &token, RelayRole::Responder).await?;
        establish_channel(
            stream,
            ChannelRole::Responder,
            &mallory,
            &viewer_key,
            &token,
        )
        .await
    });
    let viewer_result = open_viewer_channel(&offer, &viewer.identity).await;
    assert!(
        matches!(viewer_result, Err(NetError::IdentityMismatch)),
        "viewer must detect the impostor: {viewer_result:?}"
    );
    let _ = impostor.await;

    // The real host can no longer use the token (role already claimed): the relay closes it.
    let host_result = open_host_channel(&incoming, &host.identity).await;
    assert!(host_result.is_err());
    server.stop().await;
}

#[tokio::test]
async fn client_reconnects_after_server_restart() {
    let server = TestServer::start(test_config()).await;
    let viewer = online_client(server.rendezvous).await;
    let host = online_client(server.rendezvous).await;

    let (rdv, relay) = server.stop().await;
    wait_status(&viewer.handle, |s| !matches!(s, NetStatus::Online(_))).await;
    wait_status(&host.handle, |s| !matches!(s, NetStatus::Online(_))).await;
    assert!(matches!(
        viewer.handle.connect(host.identity.peer_id()).await,
        Err(NetError::NotConnected)
    ));

    // Same ports, fresh process state.
    let server = TestServer::start(ServerConfig {
        rendezvous_addr: rdv,
        relay_addr: relay,
        ..test_config()
    })
    .await;
    assert_eq!(
        wait_status(&viewer.handle, |s| matches!(s, NetStatus::Online(_))).await,
        NetStatus::Online(viewer.identity.peer_id())
    );
    wait_status(&host.handle, |s| matches!(s, NetStatus::Online(_))).await;

    // And brokering works again.
    let offer = viewer
        .handle
        .connect(host.identity.peer_id())
        .await
        .expect("connect after restart");
    assert_eq!(offer.target_public_key, host.identity.public_key());
    server.stop().await;
}

#[tokio::test]
async fn set_server_switches_immediately() {
    let server = TestServer::start(test_config()).await;
    // Start against a dead port (connection refused), then switch.
    let dead = {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap()
    };
    let identity = Arc::new(Identity::generate().unwrap());
    let (handle, _events) = spawn_rendezvous_with(
        dead.to_string(),
        identity.clone(),
        RendezvousConfig::default(),
    );
    wait_status(&handle, |s| *s == NetStatus::Offline).await;
    handle.set_server(server.rendezvous.to_string());
    let started = Instant::now();
    wait_status(&handle, |s| matches!(s, NetStatus::Online(_))).await;
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "set_server must not wait for the back-off"
    );
    server.stop().await;
}

#[tokio::test]
async fn relay_pairing_timeout_closes_lonely_socket() {
    let cfg = ServerConfig {
        pairing_timeout: Duration::from_millis(300),
        ..test_config()
    };
    let server = TestServer::start(cfg).await;
    let viewer = online_client(server.rendezvous).await;
    let mut host = online_client(server.rendezvous).await;

    let offer = viewer
        .handle
        .connect(host.identity.peer_id())
        .await
        .unwrap();
    let incoming = next_incoming(&mut host.events).await; // host never dials

    let started = Instant::now();
    let result = open_viewer_channel(&offer, &viewer.identity).await;
    let elapsed = started.elapsed();
    assert!(result.is_err(), "lonely viewer must fail");
    assert!(
        !matches!(result, Err(NetError::Timeout(_))),
        "relay should close, not client timeout: {result:?}"
    );
    assert!(
        elapsed >= Duration::from_millis(250) && elapsed < Duration::from_secs(5),
        "elapsed {elapsed:?}"
    );

    // The token is gone afterwards: a late host is turned away.
    let late = open_host_channel(&incoming, &host.identity).await;
    assert!(late.is_err());
    server.stop().await;
}

#[tokio::test]
async fn relay_idle_timeout_closes_session() {
    let cfg = ServerConfig {
        relay_idle_timeout: Duration::from_millis(300),
        ..test_config()
    };
    let server = TestServer::start(cfg).await;
    let viewer = online_client(server.rendezvous).await;
    let mut host = online_client(server.rendezvous).await;
    let offer = viewer
        .handle
        .connect(host.identity.peer_id())
        .await
        .unwrap();
    let incoming = next_incoming(&mut host.events).await;
    let (vc, hc) = tokio::join!(
        open_viewer_channel(&offer, &viewer.identity),
        open_host_channel(&incoming, &host.identity)
    );
    let (_vc, mut hc) = (vc.unwrap(), hc.unwrap());
    let r = timeout(WAIT, hc.recv())
        .await
        .expect("idle relay must be closed by the server");
    assert!(!matches!(r, Ok(Some(_))));
    server.stop().await;
}

#[tokio::test]
async fn connect_rate_limit() {
    let cfg = ServerConfig {
        connect_rate: RateLimit {
            burst: 2,
            per_sec: 0.001,
        },
        ..test_config()
    };
    let server = TestServer::start(cfg).await;
    let viewer = online_client(server.rendezvous).await;
    let target = PeerId::new(333_333_333).unwrap();
    for _ in 0..2 {
        assert!(matches!(
            viewer.handle.connect(target).await,
            Err(NetError::ConnectFailed(ConnectFailure::PeerOffline))
        ));
    }
    assert!(matches!(
        viewer.handle.connect(target).await,
        Err(NetError::ConnectFailed(ConnectFailure::RateLimited))
    ));
    server.stop().await;
}

// ---- malformed / hostile input ------------------------------------------------

type Raw = Framed<TcpStream, tokio_util::codec::LengthDelimitedCodec>;

async fn raw_connect(addr: SocketAddr) -> (Raw, [u8; 32]) {
    let stream = TcpStream::connect(addr).await.unwrap();
    let mut framed = Framed::new(stream, kr_net::framing::control_codec());
    let hello = framed.next().await.unwrap().unwrap();
    match kr_proto::decode::<ServerMsg>(&hello).unwrap() {
        ServerMsg::Hello { challenge, .. } => (framed, challenge),
        other => panic!("expected Hello, got {other:?}"),
    }
}

async fn expect_error_then_close(framed: &mut Raw, code: ErrorCode) {
    let frame = timeout(WAIT, framed.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    match kr_proto::decode::<ServerMsg>(&frame).unwrap() {
        ServerMsg::Error { code: got, .. } => assert_eq!(got, code),
        other => panic!("expected Error({code:?}), got {other:?}"),
    }
    assert!(
        timeout(WAIT, framed.next()).await.unwrap().is_none(),
        "server should close"
    );
}

async fn send_raw(framed: &mut Raw, msg: &ClientMsg) {
    framed
        .send(Bytes::from(kr_proto::encode(msg).unwrap()))
        .await
        .unwrap();
}

#[tokio::test]
async fn hostile_input_is_rejected_without_hurting_the_server() {
    let server = TestServer::start(test_config()).await;
    let id = Identity::generate().unwrap();

    // Garbage instead of Register.
    let (mut c, _) = raw_connect(server.rendezvous).await;
    c.send(Bytes::from_static(&[0xFF, 0xFF, 0xFF, 0x13, 0x37]))
        .await
        .unwrap();
    expect_error_then_close(&mut c, ErrorCode::Malformed).await;

    // Connect before Register.
    let (mut c, _) = raw_connect(server.rendezvous).await;
    send_raw(
        &mut c,
        &ClientMsg::Connect {
            request_id: 1,
            target: id.peer_id(),
        },
    )
    .await;
    expect_error_then_close(&mut c, ErrorCode::NotRegistered).await;

    // Signature over the wrong challenge.
    let (mut c, _) = raw_connect(server.rendezvous).await;
    let sig = id.sign_register_challenge(&[0u8; 32]).to_vec();
    send_raw(
        &mut c,
        &ClientMsg::Register {
            version: kr_proto::PROTOCOL_VERSION,
            public_key: id.public_key(),
            signature: sig,
        },
    )
    .await;
    expect_error_then_close(&mut c, ErrorCode::BadSignature).await;

    // Truncated signature.
    let (mut c, challenge) = raw_connect(server.rendezvous).await;
    let sig = id.sign_register_challenge(&challenge)[..10].to_vec();
    send_raw(
        &mut c,
        &ClientMsg::Register {
            version: kr_proto::PROTOCOL_VERSION,
            public_key: id.public_key(),
            signature: sig,
        },
    )
    .await;
    expect_error_then_close(&mut c, ErrorCode::BadSignature).await;

    // Wrong protocol version.
    let (mut c, challenge) = raw_connect(server.rendezvous).await;
    let sig = id.sign_register_challenge(&challenge).to_vec();
    send_raw(
        &mut c,
        &ClientMsg::Register {
            version: 999,
            public_key: id.public_key(),
            signature: sig,
        },
    )
    .await;
    expect_error_then_close(&mut c, ErrorCode::VersionMismatch).await;

    // Oversized frame header: the server just drops the connection.
    let mut s = TcpStream::connect(server.rendezvous).await.unwrap();
    s.write_all(&u32::MAX.to_be_bytes()).await.unwrap();
    let mut sink = Vec::new();
    let _ = timeout(WAIT, s.read_to_end(&mut sink))
        .await
        .expect("server should close");

    // Relay: garbage hello, unknown token, oversized hello.
    for payload in [
        vec![0, 0, 0, 3, 1, 2, 3],
        {
            let hello = RelayHello {
                version: kr_proto::PROTOCOL_VERSION,
                token: [9; 16],
                role: RelayRole::Initiator,
            };
            let b = kr_proto::encode(&hello).unwrap();
            let mut v = (b.len() as u32).to_be_bytes().to_vec();
            v.extend(b);
            v
        },
        u32::MAX.to_be_bytes().to_vec(),
    ] {
        let mut s = TcpStream::connect(server.relay).await.unwrap();
        s.write_all(&payload).await.unwrap();
        let mut sink = Vec::new();
        let _ = timeout(WAIT, s.read_to_end(&mut sink))
            .await
            .expect("relay should close");
        assert!(sink.is_empty());
    }

    // Registered client sending garbage gets Malformed errors, then is dropped after 3.
    let (mut c, challenge) = raw_connect(server.rendezvous).await;
    let sig = id.sign_register_challenge(&challenge).to_vec();
    send_raw(
        &mut c,
        &ClientMsg::Register {
            version: kr_proto::PROTOCOL_VERSION,
            public_key: id.public_key(),
            signature: sig,
        },
    )
    .await;
    let reg = c.next().await.unwrap().unwrap();
    assert_eq!(
        kr_proto::decode::<ServerMsg>(&reg).unwrap(),
        ServerMsg::Registered { id: id.peer_id() }
    );
    send_raw(&mut c, &ClientMsg::Ping { nonce: 42 }).await;
    assert_eq!(
        kr_proto::decode::<ServerMsg>(&c.next().await.unwrap().unwrap()).unwrap(),
        ServerMsg::Pong { nonce: 42 }
    );
    for _ in 0..3 {
        c.send(Bytes::from_static(&[0xEE; 8])).await.unwrap();
    }
    let mut errors = 0;
    while let Some(Ok(frame)) = timeout(WAIT, c.next()).await.unwrap() {
        assert!(matches!(
            kr_proto::decode::<ServerMsg>(&frame).unwrap(),
            ServerMsg::Error {
                code: ErrorCode::Malformed,
                ..
            }
        ));
        errors += 1;
    }
    assert_eq!(errors, 3);

    // The server is still healthy: a full brokered connection works.
    let viewer = online_client(server.rendezvous).await;
    let mut host = online_client(server.rendezvous).await;
    let offer = viewer
        .handle
        .connect(host.identity.peer_id())
        .await
        .unwrap();
    let incoming = next_incoming(&mut host.events).await;
    let (vc, hc) = tokio::join!(
        open_viewer_channel(&offer, &viewer.identity),
        open_host_channel(&incoming, &host.identity)
    );
    let (vc, mut hc) = (vc.unwrap(), hc.unwrap());
    vc.send(&SessionMsg::Chat { text: "ok".into() })
        .await
        .unwrap();
    assert_eq!(
        hc.recv().await.unwrap(),
        Some(SessionMsg::Chat { text: "ok".into() })
    );
    server.stop().await;
}

#[tokio::test]
async fn same_key_reregistration_supersedes_old_connection() {
    let server = TestServer::start(test_config()).await;
    let id = Identity::generate().unwrap();
    let register = |challenge: [u8; 32]| ClientMsg::Register {
        version: kr_proto::PROTOCOL_VERSION,
        public_key: id.public_key(),
        signature: id.sign_register_challenge(&challenge).to_vec(),
    };
    let (mut old, ch) = raw_connect(server.rendezvous).await;
    send_raw(&mut old, &register(ch)).await;
    assert!(matches!(
        kr_proto::decode::<ServerMsg>(&old.next().await.unwrap().unwrap()).unwrap(),
        ServerMsg::Registered { .. }
    ));

    let (mut new, ch) = raw_connect(server.rendezvous).await;
    send_raw(&mut new, &register(ch)).await;
    assert!(matches!(
        kr_proto::decode::<ServerMsg>(&new.next().await.unwrap().unwrap()).unwrap(),
        ServerMsg::Registered { .. }
    ));
    // Old socket is told why, then closed by the server.
    expect_error_then_close(&mut old, ErrorCode::IdConflict).await;

    // The ID still routes to the new connection.
    let viewer = online_client(server.rendezvous).await;
    let offer = viewer.handle.connect(id.peer_id()).await.unwrap();
    let frame = timeout(WAIT, new.next()).await.unwrap().unwrap().unwrap();
    match kr_proto::decode::<ServerMsg>(&frame).unwrap() {
        ServerMsg::Incoming { from, token, .. } => {
            assert_eq!(from, viewer.identity.peer_id());
            assert_eq!(token, offer.token);
        }
        other => panic!("expected Incoming, got {other:?}"),
    }
    server.stop().await;
}

#[tokio::test]
async fn duplicate_identity_is_told_about_the_conflict() {
    let server = TestServer::start(test_config()).await;
    let identity = Arc::new(Identity::generate().unwrap());
    let (first, mut first_events) = spawn_rendezvous_with(
        server.rendezvous.to_string(),
        identity.clone(),
        fast_client_config(),
    );
    wait_status(&first, |s| matches!(s, NetStatus::Online(_))).await;
    // A second app instance with the same key takes over the ID...
    let (second, _second_events) = spawn_rendezvous_with(
        server.rendezvous.to_string(),
        identity.clone(),
        fast_client_config(),
    );
    wait_status(&second, |s| matches!(s, NetStatus::Online(_))).await;
    // ...and the first one is told why it was disconnected.
    let code = timeout(WAIT, async {
        loop {
            if let Some(RendezvousEvent::ServerError { code, .. }) = first_events.recv().await {
                return code;
            }
        }
    })
    .await
    .expect("no ServerError event");
    assert_eq!(code, ErrorCode::IdConflict);
    server.stop().await;
}

// ---- security hardening ------------------------------------------------------

fn colliding_id(_: &[u8; 32]) -> PeerId {
    PeerId::new(424_242_424).unwrap()
}

async fn raw_register(addr: SocketAddr, id: &Identity) -> (Raw, ServerMsg) {
    let (mut c, challenge) = raw_connect(addr).await;
    let register = ClientMsg::Register {
        version: kr_proto::PROTOCOL_VERSION,
        public_key: id.public_key(),
        signature: id.sign_register_challenge(&challenge).to_vec(),
    };
    send_raw(&mut c, &register).await;
    let frame = timeout(WAIT, c.next()).await.unwrap().unwrap().unwrap();
    (c, kr_proto::decode(&frame).unwrap())
}

async fn expect_register_refused(addr: SocketAddr, id: &Identity, code: ErrorCode) {
    let (mut c, msg) = raw_register(addr, id).await;
    match msg {
        ServerMsg::Error { code: got, .. } => assert_eq!(got, code),
        other => panic!("expected Error({code:?}), got {other:?}"),
    }
    assert!(
        timeout(WAIT, c.next()).await.unwrap().is_none(),
        "server should close"
    );
}

#[tokio::test]
async fn id_binding_refuses_other_key_while_owner_offline_and_survives_restart() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = || ServerConfig {
        data_dir: Some(dir.path().to_path_buf()),
        id_for_key: colliding_id,
        ..test_config()
    };
    let (owner, attacker) = (Identity::generate().unwrap(), Identity::generate().unwrap());
    let id = colliding_id(&[0; 32]);

    let server = TestServer::start(cfg()).await;
    let (owner_conn, msg) = raw_register(server.rendezvous, &owner).await;
    assert_eq!(msg, ServerMsg::Registered { id });
    // Owner online: refused.
    expect_register_refused(server.rendezvous, &attacker, ErrorCode::IdConflict).await;
    // Owner offline: still refused (the old code handed the ID over here).
    drop(owner_conn);
    tokio::time::sleep(Duration::from_millis(200)).await;
    expect_register_refused(server.rendezvous, &attacker, ErrorCode::IdConflict).await;
    server.stop().await;

    // After a restart the binding is loaded from disk.
    let server = TestServer::start(cfg()).await;
    expect_register_refused(server.rendezvous, &attacker, ErrorCode::IdConflict).await;
    let (_owner_conn, msg) = raw_register(server.rendezvous, &owner).await;
    assert_eq!(msg, ServerMsg::Registered { id });
    server.stop().await;
    assert!(dir.path().join(kr_server::bindings::BINDINGS_FILE).exists());
}

#[tokio::test]
async fn id_binding_expires_after_ttl() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = || ServerConfig {
        data_dir: Some(dir.path().to_path_buf()),
        binding_ttl: Duration::from_secs(1),
        id_for_key: colliding_id,
        ..test_config()
    };
    let (owner, newcomer) = (Identity::generate().unwrap(), Identity::generate().unwrap());
    let server = TestServer::start(cfg()).await;
    let (owner_conn, msg) = raw_register(server.rendezvous, &owner).await;
    assert!(matches!(msg, ServerMsg::Registered { .. }));
    drop(owner_conn);
    expect_register_refused(server.rendezvous, &newcomer, ErrorCode::IdConflict).await;

    // Owner unseen for longer than the TTL: the ID can be claimed by a new key...
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let (newcomer_conn, msg) = raw_register(server.rendezvous, &newcomer).await;
    assert!(matches!(msg, ServerMsg::Registered { .. }), "{msg:?}");
    // ...which now owns it, also across a restart.
    expect_register_refused(server.rendezvous, &owner, ErrorCode::IdConflict).await;
    drop(newcomer_conn);
    server.stop().await;
    let server = TestServer::start(cfg()).await;
    expect_register_refused(server.rendezvous, &owner, ErrorCode::IdConflict).await;
    server.stop().await;
}

#[tokio::test]
async fn pending_connects_are_capped_per_target_and_per_pair() {
    // Unclaimed tokens expire after handshake_timeout + pairing_timeout = 0.8 s.
    let cfg = ServerConfig {
        handshake_timeout: Duration::from_millis(500),
        pairing_timeout: Duration::from_millis(300),
        ..test_config()
    };
    assert_eq!(
        (cfg.max_pending_per_target, cfg.max_pending_per_pair),
        (4, 2)
    );
    let server = TestServer::start(cfg).await;
    let mut host = online_client(server.rendezvous).await; // never answers unless told to
    let (a, b, c) = (
        online_client(server.rendezvous).await,
        online_client(server.rendezvous).await,
        online_client(server.rendezvous).await,
    );
    let target = host.identity.peer_id();
    let rate_limited = |r: Result<kr_net::ConnectOffer, NetError>| {
        matches!(r, Err(NetError::ConnectFailed(ConnectFailure::RateLimited)))
    };

    let a1 = a.handle.connect(target).await.unwrap();
    a.handle.connect(target).await.unwrap();
    assert!(
        rate_limited(a.handle.connect(target).await),
        "per-pair limit"
    );
    b.handle.connect(target).await.unwrap();
    b.handle.connect(target).await.unwrap();
    assert!(
        rate_limited(c.handle.connect(target).await),
        "per-target limit"
    );

    // A connect that pairs frees its slot.
    let incoming = timeout(WAIT, async {
        loop {
            let offer = next_incoming(&mut host.events).await;
            if offer.token == a1.token {
                return offer;
            }
        }
    })
    .await
    .unwrap();
    let (vc, hc) = tokio::join!(
        open_viewer_channel(&a1, &a.identity),
        open_host_channel(&incoming, &host.identity)
    );
    let (_vc, _hc) = (vc.unwrap(), hc.unwrap());
    c.handle.connect(target).await.unwrap();
    assert!(
        rate_limited(c.handle.connect(target).await),
        "per-target limit again"
    );

    // Unpaired tokens expire and free their slots.
    tokio::time::sleep(Duration::from_millis(1100)).await;
    a.handle.connect(target).await.unwrap();
    a.handle.connect(target).await.unwrap();
    assert!(rate_limited(a.handle.connect(target).await));
    c.handle.connect(target).await.unwrap();
    server.stop().await;
}

/// `true` if the server greets a new rendezvous connection.
async fn gets_hello(addr: SocketAddr) -> bool {
    let Ok(stream) = TcpStream::connect(addr).await else {
        return false;
    };
    let mut framed = Framed::new(stream, kr_net::framing::control_codec());
    matches!(timeout(WAIT, framed.next()).await, Ok(Some(Ok(_))))
}

#[tokio::test]
async fn global_connection_cap_covers_rendezvous_and_relay() {
    let cfg = ServerConfig {
        max_connections: 2,
        ..test_config()
    };
    let server = TestServer::start(cfg).await;
    let (first, _) = raw_connect(server.rendezvous).await;
    let _relay_conn = TcpStream::connect(server.relay).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await; // let the server accept it

    assert!(
        !gets_hello(server.rendezvous).await,
        "third connection must be refused"
    );
    let mut s = TcpStream::connect(server.relay).await.unwrap();
    let mut sink = Vec::new();
    let _ = timeout(WAIT, s.read_to_end(&mut sink))
        .await
        .expect("relay should close at the cap");

    drop(first);
    let started = Instant::now();
    while !gets_hello(server.rendezvous).await {
        assert!(started.elapsed() < WAIT, "slot was not freed");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    server.stop().await;
}

/// Broker a connection, then dial the relay with raw sockets on both ends.
async fn raw_relay_pair(server: &TestServer) -> (Transport, Transport) {
    let viewer = online_client(server.rendezvous).await;
    let mut host = online_client(server.rendezvous).await;
    let offer = viewer
        .handle
        .connect(host.identity.peer_id())
        .await
        .unwrap();
    let incoming = next_incoming(&mut host.events).await;
    let a = dial_relay(&offer.relay, &offer.token, RelayRole::Initiator)
        .await
        .unwrap();
    let b = dial_relay(&incoming.relay, &incoming.token, RelayRole::Responder)
        .await
        .unwrap();
    (a, b)
}

/// Read until EOF/error; returns (bytes read, time of EOF).
async fn drain<S: AsyncRead + Unpin>(mut s: S) -> (usize, Instant) {
    let mut total = 0;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        match s.read(&mut buf).await {
            Ok(0) | Err(_) => return (total, Instant::now()),
            Ok(n) => total += n,
        }
    }
}

#[tokio::test]
async fn relay_byte_quota_closes_the_session() {
    let cfg = ServerConfig {
        relay_max_bytes: 100_000,
        ..test_config()
    };
    let server = TestServer::start(cfg).await;
    let (mut a, b) = raw_relay_pair(&server).await;
    let writer = tokio::spawn(async move {
        let chunk = vec![7u8; 16 * 1024];
        for _ in 0..64 {
            if a.write_all(&chunk).await.is_err() {
                break;
            }
        }
        a
    });
    let (received, _) = timeout(WAIT, drain(b))
        .await
        .expect("relay must close at the quota");
    assert!(
        (65_536..100_000 + 65_536).contains(&received),
        "received {received} bytes"
    );
    let _ = writer.await;
    server.stop().await;
}

#[tokio::test]
async fn relay_rate_limit_throttles() {
    let cfg = ServerConfig {
        relay_max_rate: 200_000,
        ..test_config()
    };
    let server = TestServer::start(cfg).await;
    let (mut a, b) = raw_relay_pair(&server).await;
    let started = Instant::now();
    tokio::spawn(async move {
        let _ = a.write_all(&vec![1u8; 500_000]).await;
        let _ = a.shutdown().await;
        tokio::time::sleep(WAIT).await;
    });
    let (received, _) = timeout(WAIT, async {
        let mut b = b;
        let mut buf = vec![0u8; 64 * 1024];
        let mut total = 0;
        while total < 500_000 {
            match b.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => total += n,
            }
        }
        (total, ())
    })
    .await
    .expect("transfer stalled");
    let elapsed = started.elapsed();
    assert_eq!(received, 500_000);
    // 200 kB burst, then 200 kB/s (minus one 64 KiB overdraft): at least ~1.2 s.
    assert!(
        elapsed >= Duration::from_millis(1000),
        "too fast for the rate limit: {elapsed:?}"
    );
    server.stop().await;
}

#[tokio::test]
async fn relay_max_session_duration_closes_busy_session() {
    let cfg = ServerConfig {
        relay_max_session: Some(Duration::from_millis(600)),
        ..test_config()
    };
    let server = TestServer::start(cfg).await;
    let (mut a, b) = raw_relay_pair(&server).await;
    let started = Instant::now();
    tokio::spawn(async move {
        let chunk = vec![3u8; 4096];
        while a.write_all(&chunk).await.is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    let (_, closed_at) = timeout(WAIT, drain(b))
        .await
        .expect("max session must close the relay");
    let lived = closed_at - started;
    assert!(
        lived >= Duration::from_millis(500) && lived < Duration::from_secs(5),
        "lived {lived:?}"
    );
    server.stop().await;
}

#[tokio::test]
async fn relay_idle_timer_is_not_refreshed_by_trickle_traffic() {
    let cfg = ServerConfig {
        relay_idle_timeout: Duration::from_millis(400),
        ..test_config()
    };
    let server = TestServer::start(cfg).await;
    let (mut a, b) = raw_relay_pair(&server).await;
    let (closed_tx, closed_rx) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        let _ = closed_tx.send(drain(b).await);
    });
    tokio::pin!(closed_rx);

    // Real traffic (2 KiB every 100 ms) keeps the pair alive for 3x the idle timeout.
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(1200) {
        a.write_all(&[5u8; 2048]).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(
            futures::poll!(closed_rx.as_mut()).is_pending(),
            "closed despite real traffic"
        );
    }
    // One byte every 50 ms does not.
    let trickle_start = Instant::now();
    let closed = timeout(Duration::from_secs(3), async {
        loop {
            if a.write_all(&[1]).await.is_err() {
                return;
            }
            tokio::select! {
                _ = &mut closed_rx => return,
                _ = tokio::time::sleep(Duration::from_millis(50)) => {}
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "trickle traffic kept the relay alive");
    assert!(trickle_start.elapsed() >= Duration::from_millis(300));
    server.stop().await;
}

async fn online_client_with(server: SocketAddr, cfg: RendezvousConfig) -> Client {
    let identity = Arc::new(Identity::generate().unwrap());
    let (handle, events) = spawn_rendezvous_with(server.to_string(), identity.clone(), cfg);
    wait_status(&handle, |s| matches!(s, NetStatus::Online(_))).await;
    Client {
        identity,
        handle,
        events,
    }
}

#[tokio::test]
async fn foreign_relay_address_is_refused_unless_allowlisted() {
    // A (malicious or misconfigured) server pointing clients at another host.
    let cfg = ServerConfig {
        public_relay_host: Some("192.0.2.1".into()),
        ..test_config()
    };
    let server = TestServer::start(cfg).await;
    let viewer = online_client(server.rendezvous).await;
    let mut host = online_client(server.rendezvous).await;
    let r = viewer.handle.connect(host.identity.peer_id()).await;
    assert!(matches!(r, Err(NetError::RelayNotAllowed(_))), "{r:?}");
    let got_incoming = timeout(Duration::from_millis(500), async {
        loop {
            match host.events.recv().await {
                Some(RendezvousEvent::Incoming(_)) => return,
                Some(_) => continue,
                None => std::future::pending::<()>().await,
            }
        }
    })
    .await;
    assert!(
        got_incoming.is_err(),
        "host must ignore an offer naming a foreign relay"
    );

    let allow = RendezvousConfig {
        relay_allowlist: vec!["192.0.2.1".into()],
        ..fast_client_config()
    };
    let viewer = online_client_with(server.rendezvous, allow.clone()).await;
    let mut host = online_client_with(server.rendezvous, allow).await;
    let offer = viewer
        .handle
        .connect(host.identity.peer_id())
        .await
        .unwrap();
    assert!(matches!(&offer.relay, RelayAddr::Tcp { host, .. } if host == "192.0.2.1"));
    assert!(matches!(
        &next_incoming(&mut host.events).await.relay,
        RelayAddr::Tcp { host, .. } if host == "192.0.2.1"
    ));
    server.stop().await;
}

#[tokio::test]
async fn relay_on_the_rendezvous_host_is_allowed() {
    let cfg = ServerConfig {
        public_relay_host: Some("127.0.0.1".into()),
        ..test_config()
    };
    let server = TestServer::start(cfg).await;
    let viewer = online_client(server.rendezvous).await;
    let mut host = online_client(server.rendezvous).await;
    let offer = viewer
        .handle
        .connect(host.identity.peer_id())
        .await
        .unwrap();
    let incoming = next_incoming(&mut host.events).await;
    let (vc, hc) = tokio::join!(
        open_viewer_channel(&offer, &viewer.identity),
        open_host_channel(&incoming, &host.identity)
    );
    let (vc, mut hc) = (vc.unwrap(), hc.unwrap());
    vc.send(&SessionMsg::Chat {
        text: "same host".into(),
    })
    .await
    .unwrap();
    assert_eq!(
        hc.recv().await.unwrap(),
        Some(SessionMsg::Chat {
            text: "same host".into()
        })
    );
    server.stop().await;
}
