//! Opt-in smoke test against a deployed KOOMPI Remote server (skipped by default).
//!
//! ```text
//! KR_REMOTE_SERVER=wss://koompiremote-nid5.public.koompi.cloud \
//!     cargo test -p kr-session --test remote_smoke -- --ignored --nocapture
//! ```
//!
//! Two in-process devices with a fake screen register on that server, the
//! viewer connects with a password, and frames must arrive through the
//! server's relay. Nothing real is captured, injected or put on the clipboard.

mod common;

use std::sync::Arc;
use std::time::Instant;

use common::*;
use kr_session::*;

const PW: &str = "smoke-test pass";

async fn remote_node(server: &str, name: &str, policy: HostPolicy) -> Node {
    let identity = Arc::new(kr_net::Identity::generate().unwrap());
    let id = identity.peer_id();
    let key = identity.public_key();
    let screen = Arc::new(FakeScreen::new());
    let input = Arc::new(RecordingInput::default());
    let clip = Arc::new(MemClipboard::new());
    let backends = Backends { screen: screen.clone(), input: input.clone(), clipboard: clip.clone() };
    let downloads = tempfile::tempdir().unwrap();
    let cfg = ServiceConfig {
        server: server.into(),
        identity,
        local: peer_info(name),
        host: policy,
        downloads: downloads.path().join("Downloads"),
    };
    let (service, rx) = Service::start_with(cfg, backends, Tuning::default());
    let mut events = Events::new(rx);
    events
        .wait("online", |e| matches!(e, ServiceEvent::NetStatus(NetStatus::Online(_))).then_some(()))
        .await;
    Node { service, events, id, key, screen, input, clip, downloads }
}

#[tokio::test]
#[ignore = "needs KR_REMOTE_SERVER (a deployed server)"]
async fn frames_flow_through_a_deployed_server() {
    let server = std::env::var("KR_REMOTE_SERVER").expect("set KR_REMOTE_SERVER to the deployed server");
    init_tracing();
    let started = Instant::now();
    let mut host = remote_node(&server, "Smoke Host", password_policy(PW)).await;
    let mut viewer = remote_node(&server, "Smoke Viewer", HostPolicy::default()).await;
    let online = started.elapsed();

    let (sink, mut frames) = frame_sink();
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    viewer.service.attach_video(&snap.id, sink).unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
    host.events.role_state(Role::Host, SessionState::Connected).await;
    let connected = started.elapsed();

    let first = next_frame(&mut frames).await;
    assert!(first.keyframe, "first frame is a keyframe");
    let mut last = first.seq;
    for _ in 0..20 {
        let f = next_frame(&mut frames).await;
        assert!(f.seq > last, "frames in order");
        last = f.seq;
    }
    println!(
        "{server}: both online after {online:?}, connected after {connected:?}, 21 frames after {:?}",
        started.elapsed()
    );
}
