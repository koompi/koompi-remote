//! One `Service` against a hand-driven kr-net peer, to check wire behaviour
//! exactly (flow control, auth conventions, enforcement, dead peers).

mod common;

use std::time::Duration;

use common::*;
use kr_net::{RendezvousEvent, SecureChannel, SessionMsg, open_host_channel, open_viewer_channel};
use kr_proto::session::{AuthMode, AuthResult, RejectReason};
use kr_session::*;
use tokio::time::timeout;

const PW: &str = "pa55word";

fn frame_seqs(msgs: &[SessionMsg]) -> Vec<u64> {
    msgs.iter()
        .filter_map(|m| match m {
            SessionMsg::VideoFrame(f) => Some(f.seq),
            _ => None,
        })
        .collect()
}

/// Raw viewer: connect to `host`, send `hello`, read `HostHello` (password host).
async fn raw_viewer_hello(server: &TestServer, host: PeerId, hello: PeerInfo) -> (SecureChannel, RawPeer) {
    let peer = raw_peer(server).await;
    let offer = peer.rdv.connect(host).await.unwrap();
    let mut ch = open_viewer_channel(&offer, &peer.identity).await.unwrap();
    ch.send(&SessionMsg::ViewerHello(hello)).await.unwrap();
    match recv(&mut ch).await {
        SessionMsg::HostHello { auth, .. } => assert_eq!(auth, AuthMode::PasswordOrInteractive),
        other => panic!("expected HostHello, got {other:?}"),
    }
    (ch, peer)
}

/// Raw viewer: connect to `host`, hello, password auth. Returns the channel
/// right after `AuthResult::Accepted`.
async fn raw_viewer(server: &TestServer, host: PeerId, before_auth: Vec<SessionMsg>) -> (SecureChannel, RawPeer, Permissions) {
    let (mut ch, peer) = raw_viewer_hello(server, host, peer_info("Raw viewer")).await;
    for m in before_auth {
        ch.send(&m).await.unwrap();
    }
    ch.send(&SessionMsg::AuthRequest { password: Some(PW.into()), requested: Permissions::FULL }).await.unwrap();
    let granted = match recv(&mut ch).await {
        SessionMsg::AuthResult(AuthResult::Accepted { granted }) => granted,
        other => panic!("expected Accepted, got {other:?}"),
    };
    (ch, peer, granted)
}

#[tokio::test]
async fn host_keeps_at_most_two_frames_in_flight() {
    let server = TestServer::start().await;
    let host = node(&server, "Host", password_policy(PW), fast_tuning()).await;
    let (mut ch, _peer, _) = raw_viewer(&server, host.id, vec![]).await;

    // No acks: exactly two frames, then the host waits.
    let msgs = collect(&mut ch, Duration::from_millis(500)).await;
    assert!(matches!(msgs.first(), Some(SessionMsg::DisplayList { active: 0, .. })), "{msgs:?}");
    let seqs = frame_seqs(&msgs);
    assert_eq!(seqs.len(), 2, "two frames in flight, got {seqs:?}");
    assert_eq!(host.screen.log().produced, 2, "pull model: nothing captured beyond the window");

    // Ack the first: exactly one more.
    ch.send(&SessionMsg::FrameAck { seq: seqs[0] }).await.unwrap();
    let more = frame_seqs(&collect(&mut ch, Duration::from_millis(400)).await);
    assert_eq!(more.len(), 1, "one ack, one frame: {more:?}");

    // Unknown seq: no credit.
    ch.send(&SessionMsg::FrameAck { seq: 999_999 }).await.unwrap();
    assert!(frame_seqs(&collect(&mut ch, Duration::from_millis(300)).await).is_empty());

    // Acking the newest settles everything older too: two more.
    ch.send(&SessionMsg::FrameAck { seq: more[0] }).await.unwrap();
    let again = frame_seqs(&collect(&mut ch, Duration::from_millis(400)).await);
    assert_eq!(again.len(), 2, "{again:?}");
    assert!(again[0] > more[0]);
}

#[tokio::test]
async fn host_ignores_input_before_auth_and_without_control() {
    let server = TestServer::start().await;
    let mut policy = password_policy(PW);
    policy.default_permissions = Permissions::VIEW_ONLY;
    let host = node(&server, "Host", policy, fast_tuning()).await;
    let early = vec![
        SessionMsg::Input(InputEvent::MouseMove { x: 0.5, y: 0.5 }),
        SessionMsg::Clipboard(ClipboardData::Text("early".into())),
        SessionMsg::SelectDisplay { index: 1 },
    ];
    let (ch, _peer, granted) = raw_viewer(&server, host.id, early).await;
    assert_eq!(granted, Permissions::VIEW_ONLY);
    ch.send(&SessionMsg::Input(InputEvent::Key { code: "KeyQ".into(), down: true })).await.unwrap();
    ch.send(&SessionMsg::Input(InputEvent::ReleaseAll)).await.unwrap();
    ch.send(&SessionMsg::Clipboard(ClipboardData::Text("late".into()))).await.unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(host.input.events().is_empty());
    assert_eq!(host.input.releases(), 0);
    assert!(host.clip.applied().is_empty());
    assert!(host.screen.log().displays.is_empty(), "pre-auth SelectDisplay ignored");
}

#[tokio::test]
async fn host_fails_silent_viewer() {
    let server = TestServer::start().await;
    let tuning = Tuning { dead_after: Duration::from_millis(800), ..fast_tuning() };
    let mut host = node(&server, "Host", password_policy(PW), tuning).await;
    let (ch, _peer, _) = raw_viewer(&server, host.id, vec![]).await;
    let h = host.events.role_state(Role::Host, SessionState::Connected).await;
    // Stop reading/answering entirely.
    let f = host.events.state(&h.id, SessionState::Failed).await;
    assert_eq!(f.reason.as_deref(), Some("The connection timed out."));
    assert_eq!(f.reason_code, Some(ReasonCode::TimedOut));
    drop(ch);
}

// ------------------------------------------------------------------ raw host, Service viewer

/// Raw host: wait for the viewer's offer, open the channel, read its hello,
/// answer with `auth`.
async fn raw_host_accepting(peer: &mut RawPeer, auth: AuthMode) -> SecureChannel {
    raw_host_with(peer, peer_info("Raw host"), auth).await
}

/// [`raw_host_accepting`] with a chosen `HostHello` info.
async fn raw_host_with(peer: &mut RawPeer, hello: PeerInfo, auth: AuthMode) -> SecureChannel {
    let offer = timeout(WAIT, async {
        loop {
            if let Some(RendezvousEvent::Incoming(o)) = peer.events.recv().await {
                return o;
            }
        }
    })
    .await
    .expect("incoming offer");
    let mut ch = open_host_channel(&offer, &peer.identity).await.unwrap();
    match recv(&mut ch).await {
        SessionMsg::ViewerHello(info) => assert_eq!(info.display_name, "Viewer"),
        other => panic!("expected ViewerHello, got {other:?}"),
    }
    ch.send(&SessionMsg::HostHello { info: hello, auth }).await.unwrap();
    ch
}

async fn expect_auth_request(ch: &mut SecureChannel) -> Option<String> {
    let (password, requested) = auth_request(ch).await;
    assert_eq!(requested, DEFAULT_REQUESTED);
    password
}

async fn auth_request(ch: &mut SecureChannel) -> (Option<String>, Permissions) {
    match recv(ch).await {
        SessionMsg::AuthRequest { password, requested } => (password, requested),
        other => panic!("expected AuthRequest, got {other:?}"),
    }
}

#[tokio::test]
async fn viewer_password_required_convention() {
    let server = TestServer::start().await;
    let mut viewer = node(&server, "Viewer", HostPolicy::default(), fast_tuning()).await;
    let mut host = raw_peer(&server).await;
    let snap = viewer.service.connect(host.identity.peer_id(), None).unwrap();
    let mut ch = raw_host_accepting(&mut host, AuthMode::Password).await;

    let s = viewer.events.state(&snap.id, SessionState::Authenticating).await;
    assert_eq!(s.reason.as_deref(), Some("Password required"));
    assert_eq!((s.reason_code, s.attempts_left), (Some(ReasonCode::PasswordRequired), None));
    assert_eq!(s.peer_name.as_deref(), Some("Raw host"));

    viewer.service.submit_password(&snap.id, "first try".into()).unwrap();
    assert_eq!(expect_auth_request(&mut ch).await.as_deref(), Some("first try"));
    ch.send(&SessionMsg::AuthResult(AuthResult::Rejected { reason: RejectReason::WrongPassword })).await.unwrap();
    let s = viewer
        .events
        .wait("wrong password", |e| match e {
            ServiceEvent::SessionUpdated(s) if s.id == snap.id && s.reason_code == Some(ReasonCode::WrongPassword) => {
                Some(s.clone())
            }
            _ => None,
        })
        .await;
    assert_eq!(s.reason.as_deref(), Some("Wrong password. 2 attempts left."));
    assert_eq!(s.attempts_left, Some(2));

    viewer.service.submit_password(&snap.id, PW.into()).unwrap();
    assert_eq!(expect_auth_request(&mut ch).await.as_deref(), Some(PW));
    ch.send(&SessionMsg::AuthResult(AuthResult::Accepted { granted: Permissions::VIEW_ONLY })).await.unwrap();
    let c = viewer.events.state(&snap.id, SessionState::Connected).await;
    assert_eq!(c.granted, Some(Permissions::VIEW_ONLY));

    // DisplayList → Displays event; every frame is acked even without a sink.
    ch.send(&SessionMsg::DisplayList { displays: fake_displays(), active: 1 }).await.unwrap();
    viewer
        .events
        .wait("Displays", |e| matches!(e, ServiceEvent::Displays { active: 1, .. }).then_some(()))
        .await;
    for seq in [41, 42] {
        let frame = VideoFrame {
            seq,
            display: 1,
            width: 8,
            height: 8,
            codec: VideoCodec::Jpeg,
            keyframe: true,
            captured_ms: 0,
            rects: vec![],
            cursor: None,
            cursor_in_frame: false,
        };
        ch.send(&SessionMsg::VideoFrame(frame)).await.unwrap();
        match recv(&mut ch).await {
            SessionMsg::FrameAck { seq: acked } => assert_eq!(acked, seq),
            other => panic!("expected FrameAck, got {other:?}"),
        }
    }
    // Input is not sent while control is not granted.
    viewer.service.send_input(&snap.id, vec![InputEvent::MouseMove { x: 0.5, y: 0.5 }]).unwrap();
    viewer.service.send_chat(&snap.id, "marker".into()).unwrap();
    assert!(matches!(recv(&mut ch).await, SessionMsg::Chat { text } if text == "marker"));

    // A host-side Close ends the session.
    ch.send(&SessionMsg::Close { reason: kr_proto::session::CloseReason::HostEnded }).await.unwrap();
    let closed = viewer.events.state(&snap.id, SessionState::Closed).await;
    assert_eq!(closed.reason.as_deref(), Some("The remote device ended the session."));
    assert_eq!(closed.reason_code, Some(ReasonCode::EndedByPeer));
}

#[tokio::test]
async fn viewer_does_not_reveal_password_to_interactive_host() {
    let server = TestServer::start().await;
    let mut viewer = node(&server, "Viewer", HostPolicy::default(), fast_tuning()).await;
    let mut host = raw_peer(&server).await;
    let snap = viewer.service.connect(host.identity.peer_id(), Some("do not leak".into())).unwrap();
    let mut ch = raw_host_accepting(&mut host, AuthMode::Interactive).await;
    assert_eq!(expect_auth_request(&mut ch).await, None);
    viewer.events.state(&snap.id, SessionState::AwaitingAccept).await;
}

#[tokio::test]
async fn viewer_fails_silent_host() {
    let server = TestServer::start().await;
    let tuning = Tuning { dead_after: Duration::from_millis(800), ping_interval: Duration::from_millis(100), ..fast_tuning() };
    let mut viewer = node(&server, "Viewer", HostPolicy::default(), tuning).await;
    let mut host = raw_peer(&server).await;
    let snap = viewer.service.connect(host.identity.peer_id(), None).unwrap();
    let mut ch = raw_host_accepting(&mut host, AuthMode::Interactive).await;
    expect_auth_request(&mut ch).await;
    ch.send(&SessionMsg::AuthResult(AuthResult::Accepted { granted: Permissions::FULL })).await.unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
    // From now on the host says nothing (and answers no Ping).
    let f = viewer.events.state(&snap.id, SessionState::Failed).await;
    assert_eq!(f.reason.as_deref(), Some("The connection timed out."));
    assert_eq!(f.reason_code, Some(ReasonCode::TimedOut));
    drop(ch);
}

#[tokio::test]
async fn viewer_reports_lost_connection() {
    let server = TestServer::start().await;
    let mut viewer = node(&server, "Viewer", HostPolicy::default(), fast_tuning()).await;
    let mut host = raw_peer(&server).await;
    let snap = viewer.service.connect(host.identity.peer_id(), None).unwrap();
    let mut ch = raw_host_accepting(&mut host, AuthMode::Interactive).await;
    expect_auth_request(&mut ch).await;
    ch.send(&SessionMsg::AuthResult(AuthResult::Accepted { granted: Permissions::FULL })).await.unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
    drop(ch); // vanish without Close
    let f = viewer.events.state(&snap.id, SessionState::Failed).await;
    assert_eq!(f.reason.as_deref(), Some("The connection was lost."));
    assert_eq!(f.reason_code, Some(ReasonCode::ConnectionLost));
}

#[tokio::test]
async fn viewer_handles_host_giving_up_during_password_prompt() {
    let server = TestServer::start().await;
    let mut viewer = node(&server, "Viewer", HostPolicy::default(), fast_tuning()).await;
    let mut host = raw_peer(&server).await;
    let snap = viewer.service.connect(host.identity.peer_id(), None).unwrap();
    let ch = raw_host_accepting(&mut host, AuthMode::Password).await;
    let s = viewer.events.state(&snap.id, SessionState::Authenticating).await;
    assert_eq!(s.reason_code, Some(ReasonCode::PasswordRequired));
    // The host gave up waiting for our password (not for its own user).
    ch.send(&SessionMsg::AuthResult(AuthResult::Rejected { reason: RejectReason::AuthTimeout })).await.unwrap();
    let f = viewer.events.state(&snap.id, SessionState::Failed).await;
    assert_eq!(f.reason.as_deref(), Some("You did not enter the password in time."));
    assert_eq!((f.reason_code, f.attempts_left), (Some(ReasonCode::AuthTimeout), None));
}

// ------------------------------------------------------------------ hostile peers

fn frame(seq: u64, codec: VideoCodec, rects: Vec<FrameRect>) -> VideoFrame {
    VideoFrame {
        seq,
        display: 0,
        width: 64,
        height: 32,
        codec,
        keyframe: true,
        captured_ms: 0,
        rects,
        cursor: None,
        cursor_in_frame: false,
    }
}

fn rect(x: u32, y: u32, w: u32, h: u32, bytes: usize) -> FrameRect {
    FrameRect { x, y, w, h, data: vec![0xAB; bytes] }
}

/// Service viewer + raw host, past `Accepted { granted }`.
async fn connected_to_raw_host(
    server: &TestServer,
    viewer: &mut Node,
    options: ConnectOptions,
    granted: Permissions,
) -> (SecureChannel, RawPeer, String) {
    let mut host = raw_peer(server).await;
    let snap = viewer.service.connect_with(host.identity.peer_id(), options).unwrap();
    let mut ch = raw_host_accepting(&mut host, AuthMode::Interactive).await;
    auth_request(&mut ch).await;
    ch.send(&SessionMsg::AuthResult(AuthResult::Accepted { granted })).await.unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
    (ch, host, snap.id)
}

#[tokio::test]
async fn viewer_sanitizes_what_a_hostile_host_says() {
    let server = TestServer::start().await;
    let mut viewer = node(&server, "Viewer", HostPolicy::default(), fast_tuning()).await;
    let mut host = raw_peer(&server).await;
    let snap = viewer.service.connect(host.identity.peer_id(), None).unwrap();
    let evil = PeerInfo {
        display_name: format!("Bank\u{202E}gpj.exe\n{}", "x".repeat(200)),
        os: "\u{0007}Win\u{2066}dows ".into(),
        app_version: "1.0\r\n".into(),
    };
    let mut ch = raw_host_with(&mut host, evil, AuthMode::Interactive).await;
    expect_auth_request(&mut ch).await;
    let s = viewer.events.state(&snap.id, SessionState::AwaitingAccept).await;
    let name = s.peer_name.expect("name");
    assert_eq!(name, format!("Bankgpj.exe{}", "x".repeat(64 - 11)));
    assert_eq!(s.peer_os.as_deref(), Some("Windows"));

    // Grants beyond what we asked for (file transfer) are ignored.
    ch.send(&SessionMsg::AuthResult(AuthResult::Accepted { granted: Permissions::FULL })).await.unwrap();
    let c = viewer.events.state(&snap.id, SessionState::Connected).await;
    assert_eq!(c.granted, Some(DEFAULT_REQUESTED));

    let displays: Vec<DisplayInfo> = (0..40)
        .map(|i| DisplayInfo {
            index: i,
            name: format!("Screen\u{202E}{i}\u{0000}"),
            width: 100,
            height: 100,
            scale_milli: 1000,
            primary: i == 0,
        })
        .collect();
    ch.send(&SessionMsg::DisplayList { displays, active: 39 }).await.unwrap();
    let (list, active) = viewer
        .events
        .wait("Displays", |e| match e {
            ServiceEvent::Displays { displays, active, .. } => Some((displays.clone(), *active)),
            _ => None,
        })
        .await;
    assert_eq!((list.len(), active), (16, 0));
    assert_eq!(list[7].name, "Screen7");

    ch.send(&SessionMsg::Chat { text: "x".repeat(5000) }).await.unwrap();
    let len = viewer
        .events
        .wait("Chat", |e| match e {
            ServiceEvent::Chat { text, from_me: false, .. } => Some(text.chars().count()),
            _ => None,
        })
        .await;
    assert_eq!(len, MAX_CHAT_CHARS);
}

#[tokio::test]
async fn viewer_ignores_grants_it_did_not_request() {
    let server = TestServer::start().await;
    let mut viewer = node(&server, "Viewer", HostPolicy::default(), fast_tuning()).await;
    let mut host = raw_peer(&server).await;
    let options = ConnectOptions { requested: Some(Permissions::VIEW_ONLY), ..ConnectOptions::default() };
    let snap = viewer.service.connect_with(host.identity.peer_id(), options).unwrap();
    let mut ch = raw_host_accepting(&mut host, AuthMode::Interactive).await;
    assert_eq!(auth_request(&mut ch).await, (None, Permissions::VIEW_ONLY));
    ch.send(&SessionMsg::AuthResult(AuthResult::Accepted { granted: Permissions::FULL })).await.unwrap();
    let c = viewer.events.state(&snap.id, SessionState::Connected).await;
    assert_eq!(c.granted, Some(Permissions::VIEW_ONLY));

    ch.send(&SessionMsg::PermissionsChanged(Permissions::FULL)).await.unwrap();
    ch.send(&SessionMsg::Clipboard(ClipboardData::Text("grabbed?".into()))).await.unwrap();
    viewer.events.settle(Duration::from_millis(300)).await;
    assert_eq!(viewer.service.sessions()[0].granted, Some(Permissions::VIEW_ONLY));
    assert_eq!(viewer.clip.subscribers(), 0, "clipboard sync never started");
    assert!(viewer.clip.applied().is_empty());
    assert!(!viewer.events.any(|e| matches!(e, ServiceEvent::Clipboard { .. })));
    // Input stays off too.
    viewer.service.send_input(&snap.id, vec![InputEvent::MouseMove { x: 0.5, y: 0.5 }]).unwrap();
    viewer.service.send_chat(&snap.id, "marker".into()).unwrap();
    assert!(matches!(recv(&mut ch).await, SessionMsg::Chat { text } if text == "marker"));
}

#[tokio::test]
async fn viewer_validates_frames_and_gives_up_on_garbage() {
    let server = TestServer::start().await;
    let mut viewer = node(&server, "Viewer", HostPolicy::default(), fast_tuning()).await;
    let (mut ch, _host, sid) =
        connected_to_raw_host(&server, &mut viewer, ConnectOptions::default(), Permissions::VIEW_ONLY).await;
    let (sink, mut frames) = frame_sink();
    viewer.service.attach_video(&sid, sink).unwrap();
    assert!(matches!(recv(&mut ch).await, SessionMsg::RequestKeyframe));

    // A rect outside the frame: dropped, still acked, keyframe requested.
    ch.send(&SessionMsg::VideoFrame(frame(1, VideoCodec::Jpeg, vec![rect(60, 0, 8, 8, 16)]))).await.unwrap();
    assert!(matches!(recv(&mut ch).await, SessionMsg::FrameAck { seq: 1 }));
    assert!(matches!(recv(&mut ch).await, SessionMsg::RequestKeyframe));

    // A valid 1 MiB frame passes (the pre-auth 64 KiB limit was lifted).
    ch.send(&SessionMsg::VideoFrame(frame(2, VideoCodec::Jpeg, vec![rect(0, 0, 64, 32, 1 << 20)]))).await.unwrap();
    assert!(matches!(recv(&mut ch).await, SessionMsg::FrameAck { seq: 2 }));
    assert_eq!(next_frame(&mut frames).await.seq, 2);

    // Ten bad frames in a row: protocol error.
    for seq in 3..13 {
        ch.send(&SessionMsg::VideoFrame(frame(seq, VideoCodec::H264, vec![]))).await.unwrap();
    }
    let f = viewer.events.state(&sid, SessionState::Failed).await;
    assert_eq!(f.reason_code, Some(ReasonCode::ProtocolError));
    // The viewer says why, then hangs up.
    let mut msgs = Vec::new();
    while let Ok(Ok(Some(m))) = timeout(Duration::from_secs(2), ch.recv()).await {
        msgs.push(m);
    }
    assert!(
        msgs.iter().any(|m| matches!(m, SessionMsg::Close { reason: kr_proto::session::CloseReason::ProtocolError })),
        "{msgs:?}"
    );
    assert!(frames.try_recv().is_err(), "no invalid frame reached the sink");
}

#[tokio::test]
async fn viewer_refuses_large_messages_before_accept() {
    let server = TestServer::start().await;
    let mut viewer = node(&server, "Viewer", HostPolicy::default(), fast_tuning()).await;
    let mut host = raw_peer(&server).await;
    let snap = viewer.service.connect(host.identity.peer_id(), None).unwrap();
    let mut ch = raw_host_accepting(&mut host, AuthMode::Interactive).await;
    expect_auth_request(&mut ch).await;
    ch.send(&SessionMsg::Chat { text: "x".repeat(100 * 1024) }).await.unwrap();
    let f = viewer.events.state(&snap.id, SessionState::Failed).await;
    assert_eq!(f.reason_code, Some(ReasonCode::ProtocolError));
}

#[tokio::test]
async fn host_sanitizes_the_hello_and_limits_pings() {
    let server = TestServer::start().await;
    let mut host = node(&server, "Host", password_policy(PW), fast_tuning()).await;
    let evil = PeerInfo {
        display_name: "Support\u{202E}\u{200F} Team\t".into(),
        os: "x".repeat(1000),
        app_version: "\u{061C}9.9".into(),
    };
    let (mut ch, _peer) = raw_viewer_hello(&server, host.id, evil).await;
    let s = host.events.role_state(Role::Host, SessionState::Authenticating).await;
    assert_eq!(s.peer_name.as_deref(), Some("Support Team"));
    assert_eq!(s.peer_os.map(|o| o.chars().count()), Some(64));

    ch.send(&SessionMsg::AuthRequest { password: Some(PW.into()), requested: Permissions::VIEW_ONLY }).await.unwrap();
    assert!(matches!(recv(&mut ch).await, SessionMsg::AuthResult(AuthResult::Accepted { .. })));
    for nonce in 0..50 {
        ch.send(&SessionMsg::Ping { nonce, sent_ms: 0 }).await.unwrap();
    }
    let deadline = tokio::time::Instant::now() + Duration::from_millis(600);
    let mut pongs = 0;
    while let Ok(Ok(Some(m))) = tokio::time::timeout_at(deadline, ch.recv()).await {
        if matches!(m, SessionMsg::Pong { .. }) {
            pongs += 1;
        }
    }
    assert!((1..=8).contains(&pongs), "at most 4 pongs per second, got {pongs}");
}

#[tokio::test]
async fn host_ignores_display_switch_without_view() {
    let server = TestServer::start().await;
    let mut policy = password_policy(PW);
    policy.default_permissions = Permissions { view: false, control_input: true, clipboard: false, file_transfer: false };
    let host = node(&server, "Host", policy, fast_tuning()).await;
    let (mut ch, _peer, granted) = raw_viewer(&server, host.id, vec![]).await;
    assert!(!granted.view);
    ch.send(&SessionMsg::SelectDisplay { index: 1 }).await.unwrap();
    let msgs = collect(&mut ch, Duration::from_millis(300)).await;
    assert!(!msgs.iter().any(|m| matches!(m, SessionMsg::DisplayList { .. })), "{msgs:?}");
    assert!(host.screen.log().displays.is_empty());
}

#[tokio::test]
async fn host_tells_a_slow_viewer_it_ran_out_of_auth_time() {
    let server = TestServer::start().await;
    let tuning = Tuning { auth_timeout: Duration::from_millis(300), ..fast_tuning() };
    let mut host = node(&server, "Host", password_policy(PW), tuning).await;
    let (mut ch, _peer) = raw_viewer_hello(&server, host.id, peer_info("Slow")).await;
    assert!(matches!(
        recv(&mut ch).await,
        SessionMsg::AuthResult(AuthResult::Rejected { reason: RejectReason::AuthTimeout })
    ));
    let f = host.events.role_state(Role::Host, SessionState::Failed).await;
    assert_eq!(f.reason_code, Some(ReasonCode::TimedOut));
    assert_eq!(f.reason.as_deref(), Some("The viewer did not authenticate in time."));
}

#[tokio::test]
async fn host_refuses_large_messages_before_accept() {
    let server = TestServer::start().await;
    let mut host = node(&server, "Host", password_policy(PW), fast_tuning()).await;
    let (ch, _peer) = raw_viewer_hello(&server, host.id, peer_info("Big")).await;
    ch.send(&SessionMsg::Chat { text: "x".repeat(100 * 1024) }).await.unwrap();
    let f = host.events.role_state(Role::Host, SessionState::Failed).await;
    assert_eq!(f.reason_code, Some(ReasonCode::ProtocolError));
}
