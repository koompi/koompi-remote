//! Security behaviour between two real `Service`s (plus raw attackers where
//! needed): password throttling, key pinning, slot caps, the input kill
//! switch, requested-permission caps, chat/clipboard limits.

mod common;

use std::sync::atomic::Ordering;
use std::time::Duration;

use common::*;
use kr_session::*;

const PW: &str = "correct horse";

/// Host tuning with a 60 s first lock (tests never wait for it).
fn locking() -> Tuning {
    Tuning { auth_lockouts: vec![Duration::from_secs(60)], ..fast_tuning() }
}

async fn pair_with(host_policy: HostPolicy, host_tuning: Tuning) -> (TestServer, Node, Node) {
    let server = TestServer::start().await;
    let host = node(&server, "Host Mac", host_policy, host_tuning).await;
    let viewer = node(&server, "Viewer PC", HostPolicy::default(), fast_tuning()).await;
    (server, viewer, host)
}

/// Next update of session `id` carrying `code`.
async fn reason(events: &mut Events, id: &str, code: ReasonCode) -> SessionSnapshot {
    let id = id.to_string();
    events
        .wait(&format!("{id} -> {code}"), |e| match e {
            ServiceEvent::SessionUpdated(s) if s.id == id && s.reason_code == Some(code) => Some(s.clone()),
            _ => None,
        })
        .await
}

/// Connect with `password`; the session must fail with `TooManyAttempts`.
async fn refused(viewer: &mut Node, host: PeerId, password: &str) {
    let snap = viewer.service.connect(host, Some(password.into())).unwrap();
    let f = viewer.events.state(&snap.id, SessionState::Failed).await;
    assert_eq!(f.reason_code, Some(ReasonCode::TooManyAttempts), "{password}: {f:?}");
}

/// `(failures, locked_until_ms)` of every `AuthFailed` seen so far.
fn auth_failures(events: &Events) -> Vec<(PeerId, Option<String>, u32, Option<u64>)> {
    events
        .all
        .iter()
        .filter_map(|e| match e {
            ServiceEvent::AuthFailed { peer_id, peer_name, failures, locked_until_ms } => {
                Some((*peer_id, peer_name.clone(), *failures, *locked_until_ms))
            }
            _ => None,
        })
        .collect()
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64
}

// ------------------------------------------------------------------ password throttling

/// The reviewer's scenario: guessing across reconnects used to reset the
/// count (9 guesses, then success with full permissions).
#[tokio::test]
async fn password_guessing_across_reconnects_is_locked_out() {
    let (_server, mut viewer, mut host) = pair_with(password_policy(PW), locking()).await;

    // Session 1: two wrong guesses are answered, the third locks the key.
    let s = viewer.service.connect(host.id, Some("guess 1".into())).unwrap();
    assert_eq!(reason(&mut viewer.events, &s.id, ReasonCode::WrongPassword).await.attempts_left, Some(2));
    viewer.service.submit_password(&s.id, "guess 2".into()).unwrap();
    assert_eq!(reason(&mut viewer.events, &s.id, ReasonCode::WrongPassword).await.attempts_left, Some(1));
    viewer.service.submit_password(&s.id, "guess 3".into()).unwrap();
    let f = viewer.events.state(&s.id, SessionState::Failed).await;
    assert_eq!(f.reason_code, Some(ReasonCode::TooManyAttempts));

    // Sessions 2 and 3: refused at the first guess, without checking it.
    refused(&mut viewer, host.id, "guess 4").await;
    refused(&mut viewer, host.id, "guess 5").await;
    // The right password is refused too while the key is locked.
    refused(&mut viewer, host.id, PW).await;

    host.events.settle(Duration::from_millis(200)).await;
    let fails = auth_failures(&host.events);
    assert_eq!(fails.len(), 3, "only real checks count (no argon2 while locked): {fails:?}");
    assert_eq!(fails[0], (viewer.id, Some("Viewer PC".into()), 1, None));
    assert_eq!(fails[1].2, 2);
    let (_, _, n, locked) = fails[2];
    assert_eq!(n, 3);
    let until = locked.expect("third failure locks the key");
    assert!(until > now_ms() + 50_000 && until <= now_ms() + 61_000, "about a minute: {until}");
    assert!(!host.events.any(|e| matches!(e, ServiceEvent::SessionUpdated(s) if s.state == SessionState::Connected)));
    assert!(
        !host.events.any(|e| matches!(e, ServiceEvent::IncomingRequest { .. })),
        "a locked password login does not turn into an accept prompt"
    );
}

#[tokio::test]
async fn burst_from_many_keys_pauses_passwords_but_not_the_prompt() {
    let tuning = Tuning { auth_global_max_failures: 4, auth_global_pause: Duration::from_secs(60), ..locking() };
    let (server, mut a, mut host) = pair_with(password_policy(PW), tuning).await;
    let mut b = node(&server, "Viewer B", HostPolicy::default(), fast_tuning()).await;
    let mut c = node(&server, "Viewer C", HostPolicy::default(), fast_tuning()).await;

    // A: three failures (locks A). B: the fifth failure overall pauses everyone.
    let s = a.service.connect(host.id, Some("a1".into())).unwrap();
    reason(&mut a.events, &s.id, ReasonCode::WrongPassword).await;
    a.service.submit_password(&s.id, "a2".into()).unwrap();
    reason(&mut a.events, &s.id, ReasonCode::WrongPassword).await;
    a.service.submit_password(&s.id, "a3".into()).unwrap();
    a.events.state(&s.id, SessionState::Failed).await;
    let s = b.service.connect(host.id, Some("b1".into())).unwrap();
    reason(&mut b.events, &s.id, ReasonCode::WrongPassword).await;
    b.service.submit_password(&s.id, "b2".into()).unwrap();
    let f = b.events.state(&s.id, SessionState::Failed).await;
    assert_eq!(f.reason_code, Some(ReasonCode::TooManyAttempts));
    host.events.settle(Duration::from_millis(100)).await;
    let fails = auth_failures(&host.events);
    assert_eq!(fails.len(), 5, "{fails:?}");
    let last = fails.last().expect("AuthFailed for b2");
    assert_eq!((last.0, last.2), (b.id, 2));
    assert!(last.3.is_some(), "the global pause is reported");

    // C has never failed, but passwords are paused for everyone.
    refused(&mut c, host.id, PW).await;

    // The accept prompt still works.
    let s = c.service.connect(host.id, None).unwrap();
    let (request_id, peer_id, ..) = host.events.incoming().await;
    assert_eq!(peer_id, c.id);
    host.service.respond_incoming(&request_id, true, None).unwrap();
    c.events.state(&s.id, SessionState::Connected).await;
}

#[tokio::test]
async fn password_lock_expires_and_success_resets_it() {
    let tuning = Tuning { auth_lockouts: vec![Duration::from_millis(700)], ..fast_tuning() };
    let (_server, mut viewer, mut host) = pair_with(password_policy(PW), tuning).await;
    let s = viewer.service.connect(host.id, Some("x1".into())).unwrap();
    reason(&mut viewer.events, &s.id, ReasonCode::WrongPassword).await;
    viewer.service.submit_password(&s.id, "x2".into()).unwrap();
    reason(&mut viewer.events, &s.id, ReasonCode::WrongPassword).await;
    viewer.service.submit_password(&s.id, "x3".into()).unwrap();
    viewer.events.state(&s.id, SessionState::Failed).await;
    refused(&mut viewer, host.id, PW).await;

    tokio::time::sleep(Duration::from_millis(800)).await;
    let s = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    viewer.events.state(&s.id, SessionState::Connected).await;
    viewer.service.disconnect(&s.id).unwrap();
    viewer.events.state(&s.id, SessionState::Closed).await;

    // The success forgot the earlier failures.
    let s = viewer.service.connect(host.id, Some("x4".into())).unwrap();
    reason(&mut viewer.events, &s.id, ReasonCode::WrongPassword).await;
    host.events.settle(Duration::from_millis(100)).await;
    assert_eq!(auth_failures(&host.events).last().map(|f| f.2), Some(1));
}

// ------------------------------------------------------------------ key pinning

#[tokio::test]
async fn pinned_key_mismatch_fails_before_contacting_the_host() {
    let (_server, mut viewer, mut host) = pair_with(password_policy(PW), fast_tuning()).await;
    let options = ConnectOptions {
        password: Some(PW.into()),
        expected_key: Some([7u8; 32]),
        ..ConnectOptions::default()
    };
    let snap = viewer.service.connect_with(host.id, options).unwrap();
    let f = viewer.events.state(&snap.id, SessionState::Failed).await;
    assert_eq!(f.reason_code, Some(ReasonCode::IdentityChanged));
    assert_eq!(
        f.reason.as_deref(),
        Some("The remote device's identity has changed since your last connection. It may be an impersonator.")
    );
    assert_eq!((f.peer_key, f.peer_fingerprint), (None, None), "no channel was opened");

    // The host never heard from us: no hello, no password, no prompt.
    host.events.settle(Duration::from_millis(500)).await;
    assert!(!host.events.any(|e| matches!(
        e,
        ServiceEvent::SessionUpdated(s) if s.state != SessionState::Connecting || s.peer_name.is_some()
    )));
    assert!(auth_failures(&host.events).is_empty());
}

#[tokio::test]
async fn pinned_key_match_connects_and_reports_the_key() {
    let (_server, mut viewer, mut host) = pair_with(password_policy(PW), fast_tuning()).await;
    let options =
        ConnectOptions { password: Some(PW.into()), expected_key: Some(host.key), ..ConnectOptions::default() };
    let snap = viewer.service.connect_with(host.id, options).unwrap();
    let c = viewer.events.state(&snap.id, SessionState::Connected).await;
    assert_eq!(c.peer_key, Some(host.key));
    assert_eq!(c.peer_fingerprint.as_deref(), Some(fingerprint_of(&host.key).as_str()));
    let h = host.events.role_state(Role::Host, SessionState::Connected).await;
    assert_eq!(h.peer_key, Some(viewer.key));
}

// ------------------------------------------------------------------ requested permissions

#[tokio::test]
async fn viewer_gets_no_more_than_it_requested() {
    let (_server, mut viewer, mut host) = pair_with(password_policy(PW), fast_tuning()).await;
    let options = ConnectOptions {
        password: Some(PW.into()),
        requested: Some(Permissions::VIEW_ONLY),
        ..ConnectOptions::default()
    };
    let snap = viewer.service.connect_with(host.id, options).unwrap();
    let c = viewer.events.state(&snap.id, SessionState::Connected).await;
    assert_eq!(c.granted, Some(Permissions::VIEW_ONLY));
    let h = host.events.role_state(Role::Host, SessionState::Connected).await;
    assert_eq!(h.granted, Some(Permissions::VIEW_ONLY));
    host.service.update_permissions(&h.id, Permissions::FULL).unwrap();
    viewer.events.settle(Duration::from_millis(300)).await;
    assert_eq!(viewer.service.sessions()[0].granted, Some(Permissions::VIEW_ONLY));
    assert_eq!(viewer.clip.subscribers(), 0, "no clipboard sync without asking for it");
}

// ------------------------------------------------------------------ input kill switch

#[tokio::test]
async fn input_flood_ends_the_session_with_protocol_error() {
    let (_server, mut viewer, mut host) = pair_with(password_policy(PW), fast_tuning()).await;
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
    let h = host.events.role_state(Role::Host, SessionState::Connected).await;

    host.input.full.store(true, Ordering::SeqCst);
    viewer.service.send_input(&snap.id, vec![InputEvent::MouseMove { x: 0.5, y: 0.5 }]).unwrap();
    let f = host.events.state(&h.id, SessionState::Failed).await;
    assert_eq!(f.reason_code, Some(ReasonCode::ProtocolError));
    let v = viewer.events.state(&snap.id, SessionState::Failed).await;
    assert_eq!(v.reason_code, Some(ReasonCode::ProtocolError));
    assert!(host.input.cancels() >= 1, "queued input dropped");
}

#[tokio::test]
async fn shutdown_cancels_pending_input_at_once() {
    let (_server, mut viewer, mut host) = pair_with(password_policy(PW), fast_tuning()).await;
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
    host.events.role_state(Role::Host, SessionState::Connected).await;
    assert_eq!(host.input.cancels(), 0);
    host.service.shutdown();
    assert!(host.input.cancels() >= 1, "synchronously, not only when session tasks get to run");
}

// ------------------------------------------------------------------ host slots

#[tokio::test]
async fn unanswered_offers_do_not_lock_out_a_viewer() {
    // Server-side pending limits off: only the host's own caps apply.
    let server = TestServer::start_with(|cfg| {
        cfg.max_pending_per_target = 0;
        cfg.max_pending_per_pair = 0;
    })
    .await;
    let mut host = node(&server, "Host Mac", password_policy(PW), fast_tuning()).await;
    let attacker = raw_peer(&server).await;
    let mut brokered = 0;
    for _ in 0..16 {
        // Never dials the relay: the host's session waits in Connecting.
        if attacker.rdv.connect(host.id).await.is_ok() {
            brokered += 1;
        }
    }
    assert_eq!(brokered, 16);
    host.events.settle(Duration::from_millis(300)).await;
    let from_attacker = |host: &Node| {
        host.service.sessions().iter().filter(|s| s.peer_id == attacker.identity.peer_id() && !s.state.is_ended()).count()
    };
    assert_eq!(from_attacker(&host), 2, "two pending sessions per viewer key");

    let mut viewer = node(&server, "Viewer PC", HostPolicy::default(), fast_tuning()).await;
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
}

#[tokio::test]
async fn pending_sessions_are_capped_in_total() {
    let server = TestServer::start_with(|cfg| {
        cfg.max_pending_per_target = 0;
        cfg.max_pending_per_pair = 0;
    })
    .await;
    let mut host = node(&server, "Host Mac", password_policy(PW), fast_tuning()).await;
    let mut attackers = Vec::new();
    for _ in 0..5 {
        let a = raw_peer(&server).await;
        for _ in 0..3 {
            a.rdv.connect(host.id).await.unwrap();
        }
        attackers.push(a);
    }
    host.events.settle(Duration::from_millis(300)).await;
    let pending = host.service.sessions().iter().filter(|s| !s.state.is_ended()).count();
    assert_eq!(pending, 8, "5 keys x 2 allowed, capped at 8 in total");
}

// ------------------------------------------------------------------ prompts, chat, clipboard

#[tokio::test]
async fn incoming_request_carries_its_deadline() {
    let tuning = Tuning { incoming_timeout: Duration::from_secs(30), ..fast_tuning() };
    let (_server, viewer, mut host) = pair_with(HostPolicy::default(), tuning).await;
    let before = now_ms();
    viewer.service.connect(host.id, None).unwrap();
    let expires = host
        .events
        .wait("IncomingRequest", |e| match e {
            ServiceEvent::IncomingRequest { expires_ms, .. } => Some(*expires_ms),
            _ => None,
        })
        .await;
    assert!(expires >= before + 30_000 && expires <= now_ms() + 30_000, "{expires}");
}

#[tokio::test]
async fn chat_is_capped_both_ways() {
    let (_server, mut viewer, mut host) = pair_with(password_policy(PW), fast_tuning()).await;
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
    host.events.role_state(Role::Host, SessionState::Connected).await;
    viewer.service.send_chat(&snap.id, "ក".repeat(5000)).unwrap();
    let chat_len = |from_me: bool| {
        move |e: &ServiceEvent| match e {
            ServiceEvent::Chat { from_me: f, text, .. } if *f == from_me => Some(text.chars().count()),
            _ => None,
        }
    };
    assert_eq!(viewer.events.wait("own chat", chat_len(true)).await, MAX_CHAT_CHARS);
    assert_eq!(host.events.wait("peer chat", chat_len(false)).await, MAX_CHAT_CHARS);
}

#[tokio::test]
async fn clipboard_event_only_when_applied() {
    let (_server, mut viewer, mut host) = pair_with(password_policy(PW), fast_tuning()).await;
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
    host.events.role_state(Role::Host, SessionState::Connected).await;
    eventually("subscribed", || viewer.clip.subscribers() == 1 && host.clip.subscribers() == 1).await;

    host.clip.refuse.store(true, Ordering::SeqCst);
    viewer.clip.copy("refused text");
    host.events.settle(Duration::from_millis(300)).await;
    assert!(!host.events.any(|e| matches!(e, ServiceEvent::Clipboard { .. })), "not applied → no event");

    host.clip.refuse.store(false, Ordering::SeqCst);
    viewer.clip.copy("accepted text");
    let text = host
        .events
        .wait("Clipboard", |e| match e {
            ServiceEvent::Clipboard { text, .. } => Some(text.clone()),
            _ => None,
        })
        .await;
    assert_eq!(text, "accepted text");
}
