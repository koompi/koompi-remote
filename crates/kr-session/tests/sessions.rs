//! End-to-end: two `Service`s with fake backends against an in-process kr-server.

mod common;

use std::time::Duration;

use common::*;
use kr_session::*;

const PW: &str = "s3cret pass";

/// Viewer connects with the right password; returns (viewer session, host session).
async fn connect_with_password(viewer: &mut Node, host: &mut Node) -> (String, String) {
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
    let host_snap = host.events.role_state(Role::Host, SessionState::Connected).await;
    (snap.id, host_snap.id)
}

async fn pair(host_policy: HostPolicy) -> (TestServer, Node, Node) {
    let server = TestServer::start().await;
    let host = node(&server, "Host Mac", host_policy, fast_tuning()).await;
    let viewer = node(&server, "Viewer PC", HostPolicy::default(), fast_tuning()).await;
    (server, viewer, host)
}

#[tokio::test]
async fn password_accept() {
    let (_server, mut viewer, mut host) = pair(password_policy(PW)).await;
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    assert_eq!(snap.state, SessionState::Connecting);
    assert_eq!(snap.role, Role::Viewer);
    assert_eq!(snap.peer_id, host.id);

    // Password check in progress: authenticating without a reason (no dialog).
    let auth = viewer.events.state(&snap.id, SessionState::Authenticating).await;
    assert_eq!((auth.reason, auth.reason_code, auth.attempts_left), (None, None, None));
    // Nothing to answer while the check is in progress (or once connected).
    assert!(matches!(viewer.service.submit_password(&snap.id, PW.into()), Err(SessionError::InvalidState(_))));
    let connected = viewer.events.state(&snap.id, SessionState::Connected).await;
    // Viewers ask for everything (file transfer included) by default.
    assert_eq!(connected.granted, Some(DEFAULT_REQUESTED));
    assert_eq!((connected.reason_code, connected.attempts_left), (None, None));
    // The verified host key and its fingerprint (what the app pins).
    assert_eq!(connected.peer_key, Some(host.key));
    assert_eq!(connected.peer_fingerprint, Some(fingerprint_of(&host.key)));
    assert_eq!(connected.peer_name.as_deref(), Some("Host Mac"));
    assert_eq!(connected.peer_os.as_deref(), Some("TestOS 1.0"));

    let displays = viewer
        .events
        .wait("Displays", |e| match e {
            ServiceEvent::Displays { session_id, displays, active } if *session_id == snap.id => {
                Some((displays.clone(), *active))
            }
            _ => None,
        })
        .await;
    assert_eq!(displays, (fake_displays(), 0));

    let h = host.events.role_state(Role::Host, SessionState::Connected).await;
    assert_eq!(h.peer_id, viewer.id);
    assert_eq!(h.peer_name.as_deref(), Some("Viewer PC"));
    assert_eq!(h.granted, Some(DEFAULT_REQUESTED));
    assert_eq!(h.peer_key, Some(viewer.key));
    assert_eq!(h.peer_fingerprint, Some(fingerprint_of(&viewer.key)));
    assert!(!host.events.any(|e| matches!(e, ServiceEvent::IncomingRequest { .. })), "no prompt on password accept");
    assert_eq!(host.screen.log().starts, vec![(0, Quality::Balanced)]);
    assert_eq!(viewer.service.sessions().len(), 1);
    assert_eq!(host.service.sessions().len(), 1);
}

#[tokio::test]
async fn password_accept_grants_default_permissions() {
    let mut policy = password_policy(PW);
    policy.default_permissions = Permissions::VIEW_ONLY;
    policy.default_quality = Quality::Speed;
    let (_server, mut viewer, mut host) = pair(policy).await;
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    let c = viewer.events.state(&snap.id, SessionState::Connected).await;
    assert_eq!(c.granted, Some(Permissions::VIEW_ONLY));
    host.events.role_state(Role::Host, SessionState::Connected).await;
    eventually("stream started", || !host.screen.log().starts.is_empty()).await;
    assert_eq!(host.screen.log().starts, vec![(0, Quality::Speed)]);
}

#[tokio::test]
async fn wrong_password_then_retry_succeeds() {
    let (_server, mut viewer, mut host) = pair(password_policy(PW)).await;
    let snap = viewer.service.connect(host.id, Some("nope".into())).unwrap();
    let wrong = viewer
        .events
        .wait("wrong password prompt", |e| match e {
            ServiceEvent::SessionUpdated(s) if s.id == snap.id && s.reason.is_some() => Some(s.clone()),
            _ => None,
        })
        .await;
    assert_eq!(wrong.state, SessionState::Authenticating);
    assert_eq!(wrong.reason.as_deref(), Some("Wrong password. 2 attempts left."));
    assert_eq!((wrong.reason_code, wrong.attempts_left), (Some(ReasonCode::WrongPassword), Some(2)));
    // The host keeps the channel open and is still authenticating.
    host.events.role_state(Role::Host, SessionState::Authenticating).await;

    viewer.service.submit_password(&snap.id, PW.into()).unwrap();
    let c = viewer.events.state(&snap.id, SessionState::Connected).await;
    assert_eq!((c.reason, c.reason_code, c.attempts_left), (None, None, None));
    host.events.role_state(Role::Host, SessionState::Connected).await;
}

#[tokio::test]
async fn three_wrong_passwords_fail() {
    let (_server, mut viewer, mut host) = pair(password_policy(PW)).await;
    let snap = viewer.service.connect(host.id, Some("bad1".into())).unwrap();
    let reason_of = |id: String| {
        move |e: &ServiceEvent| match e {
            ServiceEvent::SessionUpdated(s) if s.id == id && s.reason.is_some() => Some(s.clone()),
            _ => None,
        }
    };
    let s = viewer.events.wait("1st rejection", reason_of(snap.id.clone())).await;
    assert_eq!(s.reason.as_deref(), Some("Wrong password. 2 attempts left."));
    assert_eq!((s.reason_code, s.attempts_left), (Some(ReasonCode::WrongPassword), Some(2)));
    // Only valid while a password is asked for.
    viewer.service.submit_password(&snap.id, "bad2".into()).unwrap();
    let s = viewer.events.wait("2nd rejection", reason_of(snap.id.clone())).await;
    assert_eq!((s.state, s.reason.as_deref()), (SessionState::Authenticating, Some("Wrong password. 1 attempt left.")));
    assert_eq!((s.reason_code, s.attempts_left), (Some(ReasonCode::WrongPassword), Some(1)));
    viewer.service.submit_password(&snap.id, "bad3".into()).unwrap();
    let failed = viewer.events.state(&snap.id, SessionState::Failed).await;
    assert_eq!(failed.reason.as_deref(), Some("Too many wrong password attempts."));
    assert_eq!((failed.reason_code, failed.attempts_left), (Some(ReasonCode::TooManyAttempts), None));

    let h = host.events.role_state(Role::Host, SessionState::Failed).await;
    assert_eq!(h.reason.as_deref(), Some("Too many wrong password attempts."));
    assert_eq!(h.reason_code, Some(ReasonCode::TooManyAttempts));
    assert!(host.screen.log().starts.is_empty(), "nothing streamed");
    assert!(matches!(
        viewer.service.submit_password(&snap.id, PW.into()),
        Err(SessionError::InvalidState(_))
    ));
}

#[tokio::test]
async fn interactive_accept_with_chosen_permissions() {
    let (_server, mut viewer, mut host) = pair(HostPolicy::default()).await;
    let snap = viewer.service.connect(host.id, None).unwrap();
    viewer.events.state(&snap.id, SessionState::AwaitingAccept).await;

    let host_snap = host.events.role_state(Role::Host, SessionState::AwaitingAccept).await;
    let (request_id, peer_id, peer, requested) = host.events.incoming().await;
    assert_eq!(request_id, host_snap.id, "request id = host session id");
    assert_eq!(peer_id, viewer.id);
    assert_eq!(peer, peer_info("Viewer PC"));
    assert_eq!(requested, DEFAULT_REQUESTED);

    let chosen = Permissions { view: true, control_input: false, clipboard: true, file_transfer: false };
    host.service.respond_incoming(&request_id, true, Some(chosen)).unwrap();
    let c = viewer.events.state(&snap.id, SessionState::Connected).await;
    assert_eq!(c.granted, Some(chosen));
    let h = host.events.state(&request_id, SessionState::Connected).await;
    assert_eq!(h.granted, Some(chosen));
    // Answered requests are gone.
    assert!(matches!(host.service.respond_incoming(&request_id, true, None), Err(SessionError::NotFound(_))));
}

#[tokio::test]
async fn interactive_accept_without_permissions_uses_policy_defaults() {
    let policy = HostPolicy { default_permissions: Permissions::VIEW_ONLY, ..HostPolicy::default() };
    let (_server, mut viewer, mut host) = pair(policy).await;
    let snap = viewer.service.connect(host.id, None).unwrap();
    let (request_id, ..) = host.events.incoming().await;
    host.service.respond_incoming(&request_id, true, None).unwrap();
    let c = viewer.events.state(&snap.id, SessionState::Connected).await;
    assert_eq!(c.granted, Some(Permissions::VIEW_ONLY));
}

#[tokio::test]
async fn interactive_decline() {
    let (_server, mut viewer, mut host) = pair(HostPolicy::default()).await;
    let snap = viewer.service.connect(host.id, None).unwrap();
    let (request_id, ..) = host.events.incoming().await;
    host.service.respond_incoming(&request_id, false, None).unwrap();
    let f = viewer.events.state(&snap.id, SessionState::Failed).await;
    assert_eq!(f.reason.as_deref(), Some("The remote user declined the connection."));
    assert_eq!(f.reason_code, Some(ReasonCode::Declined));
    let h = host.events.state(&request_id, SessionState::Closed).await;
    assert_eq!(h.reason.as_deref(), Some("You declined the connection."));
    assert_eq!(h.reason_code, Some(ReasonCode::DeclinedByMe));
    assert!(host.screen.log().starts.is_empty());
}

#[tokio::test]
async fn interactive_timeout() {
    let server = TestServer::start().await;
    let tuning = Tuning { incoming_timeout: Duration::from_millis(400), ..fast_tuning() };
    let mut host = node(&server, "Host", HostPolicy::default(), tuning).await;
    let mut viewer = node(&server, "Viewer", HostPolicy::default(), fast_tuning()).await;

    let snap = viewer.service.connect(host.id, None).unwrap();
    let (request_id, ..) = host.events.incoming().await;
    let cancelled = host
        .events
        .wait("IncomingCancelled", |e| match e {
            ServiceEvent::IncomingCancelled { request_id } => Some(request_id.clone()),
            _ => None,
        })
        .await;
    assert_eq!(cancelled, request_id);
    let f = viewer.events.state(&snap.id, SessionState::Failed).await;
    assert_eq!(f.reason.as_deref(), Some("The remote user did not respond in time."));
    assert_eq!(f.reason_code, Some(ReasonCode::AcceptTimeout));
    let h = host.events.state(&request_id, SessionState::Failed).await;
    assert_eq!(h.reason.as_deref(), Some("Nobody answered the connection request in time."));
    assert_eq!(h.reason_code, Some(ReasonCode::AcceptTimeout));
    assert!(matches!(host.service.respond_incoming(&request_id, true, None), Err(SessionError::NotFound(_))));
}

#[tokio::test]
async fn always_ask_prompts_even_with_the_right_password() {
    let mut policy = password_policy(PW);
    policy.always_ask = true;
    let (_server, mut viewer, mut host) = pair(policy).await;
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    viewer.events.state(&snap.id, SessionState::AwaitingAccept).await;
    let (request_id, ..) = host.events.incoming().await;
    host.service.respond_incoming(&request_id, true, None).unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
}

#[tokio::test]
async fn no_password_given_falls_back_to_prompt() {
    let (_server, mut viewer, mut host) = pair(password_policy(PW)).await;
    let snap = viewer.service.connect(host.id, None).unwrap();
    viewer.events.state(&snap.id, SessionState::AwaitingAccept).await;
    let (request_id, ..) = host.events.incoming().await;
    host.service.respond_incoming(&request_id, true, None).unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
}

#[tokio::test]
async fn accept_incoming_false_rejects_with_host_busy() {
    let policy = HostPolicy { accept_incoming: false, ..password_policy(PW) };
    let (_server, mut viewer, mut host) = pair(policy).await;
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    let f = viewer.events.state(&snap.id, SessionState::Failed).await;
    assert_eq!(f.reason.as_deref(), Some("The remote device is not accepting connections."));
    assert_eq!(f.reason_code, Some(ReasonCode::IncomingDisabled));
    let h = host.events.role_state(Role::Host, SessionState::Failed).await;
    assert_eq!(h.reason.as_deref(), Some("Incoming connections are turned off."));
    assert_eq!(h.reason_code, Some(ReasonCode::IncomingDisabled));
    assert!(!host.events.any(|e| matches!(e, ServiceEvent::IncomingRequest { .. })));

    // Policy applies live.
    host.service.set_host_policy(password_policy(PW));
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
}

#[tokio::test]
async fn frames_reach_the_sink_and_encode() {
    let (_server, mut viewer, mut host) = pair(password_policy(PW)).await;
    let (sink, mut frames) = frame_sink();
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    // Attaching before the session is connected is allowed.
    viewer.service.attach_video(&snap.id, sink).unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
    host.events.role_state(Role::Host, SessionState::Connected).await;

    let first = next_frame(&mut frames).await;
    assert!(first.keyframe, "first frame is a keyframe");
    let packet = encode_video_packet(&first);
    assert_eq!(&packet[..2], &[PACKET_MAGIC, PACKET_VERSION]);
    assert_eq!(packet[3] & 1, 1);
    let mut last = first.seq;
    for _ in 0..20 {
        let f = next_frame(&mut frames).await;
        assert!(f.seq > last, "frames in order");
        last = f.seq;
    }

    let stats = viewer
        .events
        .wait("viewer stats", |e| match e {
            ServiceEvent::Stats { session_id, fps, kbps, .. } if *session_id == snap.id && *fps > 0.0 => {
                Some((*fps, *kbps))
            }
            _ => None,
        })
        .await;
    assert!(stats.1 > 0.0);
    // Host reports frames sent.
    host.events
        .wait("host stats", |e| matches!(e, ServiceEvent::Stats { fps, .. } if *fps > 0.0).then_some(()))
        .await;

    // Re-attach: replaces the sink and asks for a keyframe.
    let (sink2, mut frames2) = frame_sink();
    viewer.service.attach_video(&snap.id, sink2).unwrap();
    eventually("keyframe requested", || host.screen.log().keyframe_requests >= 1).await;
    let mut saw_key = false;
    for _ in 0..50 {
        if next_frame(&mut frames2).await.keyframe {
            saw_key = true;
            break;
        }
    }
    assert!(saw_key, "keyframe after re-attach");

    // A sink that returns false is dropped; frames are still acked (stream keeps flowing).
    let dead: VideoSink = std::sync::Arc::new(|_: &VideoFrame| false);
    viewer.service.attach_video(&snap.id, dead).unwrap();
    let before = host.screen.log().produced;
    eventually("stream keeps flowing without a sink", || host.screen.log().produced > before + 10).await;
}

#[tokio::test]
async fn latency_is_measured() {
    let server = TestServer::start().await;
    let tuning = Tuning { ping_interval: Duration::from_millis(100), ..fast_tuning() };
    let mut host = node(&server, "Host", password_policy(PW), tuning.clone()).await;
    let mut viewer = node(&server, "Viewer", HostPolicy::default(), tuning).await;
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
    host.events.role_state(Role::Host, SessionState::Connected).await;
    viewer
        .events
        .wait("stats with latency", |e| {
            matches!(e, ServiceEvent::Stats { latency_ms: Some(ms), .. } if *ms < 1000).then_some(())
        })
        .await;
}

#[tokio::test]
async fn input_requires_control_and_stops_after_revoke() {
    let (_server, mut viewer, mut host) = pair(password_policy(PW)).await;
    let (vid, hid) = connect_with_password(&mut viewer, &mut host).await;

    let events = vec![
        InputEvent::MouseMove { x: 0.5, y: 0.25 },
        InputEvent::Key { code: "KeyA".into(), down: true },
        InputEvent::Key { code: "KeyA".into(), down: false },
    ];
    viewer.service.send_input(&vid, events.clone()).unwrap();
    eventually("input delivered", || host.input.events().len() == 3).await;
    assert_eq!(host.input.events(), events.iter().cloned().map(|e| (0, e)).collect::<Vec<_>>());
    viewer.service.send_input(&vid, vec![InputEvent::ReleaseAll]).unwrap();
    eventually("ReleaseAll -> release_all", || host.input.releases() == 1).await;
    assert_eq!(host.input.cancels(), 0);

    // Revoke control.
    let revoked = Permissions { control_input: false, ..DEFAULT_REQUESTED };
    host.service.update_permissions(&hid, revoked).unwrap();
    let h = host
        .events
        .wait("host granted updated", |e| match e {
            ServiceEvent::SessionUpdated(s) if s.id == hid && s.granted == Some(revoked) => Some(s.clone()),
            _ => None,
        })
        .await;
    assert_eq!(h.state, SessionState::Connected);
    viewer
        .events
        .wait("viewer sees revoke", |e| match e {
            ServiceEvent::SessionUpdated(s) if s.id == vid && s.granted == Some(revoked) => Some(()),
            _ => None,
        })
        .await;
    assert_eq!(host.input.cancels(), 1, "revoking control is the kill switch: queue dropped, keys released");

    viewer.service.send_input(&vid, vec![InputEvent::MouseMove { x: 0.1, y: 0.1 }]).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(host.input.events().len(), 3, "no input after revoke");

    // Grant it back (capped at what the viewer asked for).
    host.service.update_permissions(&hid, Permissions::FULL).unwrap();
    viewer
        .events
        .wait("viewer sees grant", |e| match e {
            ServiceEvent::SessionUpdated(s) if s.id == vid && s.granted == Some(DEFAULT_REQUESTED) => Some(()),
            _ => None,
        })
        .await;
    viewer.service.send_input(&vid, vec![InputEvent::MouseMove { x: 0.9, y: 0.9 }]).unwrap();
    eventually("input after re-grant", || host.input.events().len() == 4).await;

    // update_permissions is host-only.
    assert!(matches!(viewer.service.update_permissions(&vid, revoked), Err(SessionError::InvalidState(_))));
}

#[tokio::test]
async fn no_input_without_control_permission() {
    let mut policy = password_policy(PW);
    policy.default_permissions = Permissions::VIEW_ONLY;
    let (_server, mut viewer, mut host) = pair(policy).await;
    let (vid, _hid) = connect_with_password(&mut viewer, &mut host).await;
    viewer.service.send_input(&vid, vec![InputEvent::MouseMove { x: 0.5, y: 0.5 }]).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(host.input.events().is_empty());
}

#[tokio::test]
async fn chat_both_ways() {
    let (_server, mut viewer, mut host) = pair(password_policy(PW)).await;
    let (vid, hid) = connect_with_password(&mut viewer, &mut host).await;

    viewer.service.send_chat(&vid, "hello host".into()).unwrap();
    let mine = viewer
        .events
        .wait("own chat echo", |e| match e {
            ServiceEvent::Chat { session_id, from_me: true, text, .. } if *session_id == vid => Some(text.clone()),
            _ => None,
        })
        .await;
    assert_eq!(mine, "hello host");
    let got = host
        .events
        .wait("host receives chat", |e| match e {
            ServiceEvent::Chat { session_id, from_me: false, text, .. } if *session_id == hid => Some(text.clone()),
            _ => None,
        })
        .await;
    assert_eq!(got, "hello host");

    host.service.send_chat(&hid, "hi viewer".into()).unwrap();
    host.events
        .wait("host echo", |e| matches!(e, ServiceEvent::Chat { from_me: true, text, .. } if text == "hi viewer").then_some(()))
        .await;
    viewer
        .events
        .wait("viewer receives", |e| {
            matches!(e, ServiceEvent::Chat { from_me: false, text, .. } if text == "hi viewer").then_some(())
        })
        .await;
}

#[tokio::test]
async fn clipboard_both_ways() {
    let (_server, mut viewer, mut host) = pair(password_policy(PW)).await;
    let (vid, hid) = connect_with_password(&mut viewer, &mut host).await;
    eventually("both sides subscribed", || viewer.clip.subscribers() == 1 && host.clip.subscribers() == 1).await;

    viewer.clip.copy("from viewer");
    eventually("host applied", || host.clip.applied() == vec![ClipboardData::Text("from viewer".into())]).await;
    host.events
        .wait("host clipboard event", |e| match e {
            ServiceEvent::Clipboard { session_id, text } if *session_id == hid && text == "from viewer" => Some(()),
            _ => None,
        })
        .await;

    host.clip.copy("from host");
    eventually("viewer applied", || viewer.clip.applied() == vec![ClipboardData::Text("from host".into())]).await;
    viewer
        .events
        .wait("viewer clipboard event", |e| match e {
            ServiceEvent::Clipboard { session_id, text } if *session_id == vid && text == "from host" => Some(()),
            _ => None,
        })
        .await;

    // Explicit push.
    viewer.service.send_clipboard_text(&vid, "pushed".into()).unwrap();
    eventually("push applied", || host.clip.applied().len() == 2).await;

    // Sync off on the viewer: no automatic sync in either direction.
    viewer.service.set_clipboard_sync(&vid, false).unwrap();
    eventually("viewer unsubscribed", || viewer.clip.subscribers() == 0).await;
    viewer.clip.copy("not synced");
    host.clip.copy("not applied");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(host.clip.applied().len(), 2);
    assert_eq!(viewer.clip.applied().len(), 1);
}

#[tokio::test]
async fn no_clipboard_without_permission() {
    let mut policy = password_policy(PW);
    policy.default_permissions = Permissions { view: true, control_input: true, clipboard: false, file_transfer: false };
    let (_server, mut viewer, mut host) = pair(policy).await;
    let (vid, hid) = connect_with_password(&mut viewer, &mut host).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(viewer.clip.subscribers(), 0);
    assert_eq!(host.clip.subscribers(), 0);
    viewer.clip.copy("secret");
    host.clip.copy("secret too");
    assert!(matches!(
        viewer.service.send_clipboard_text(&vid, "x".into()),
        Err(SessionError::InvalidState(_))
    ));
    assert!(matches!(host.service.send_clipboard_text(&hid, "x".into()), Err(SessionError::InvalidState(_))));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(host.clip.applied().is_empty());
    assert!(viewer.clip.applied().is_empty());
    assert!(!viewer.events.any(|e| matches!(e, ServiceEvent::Clipboard { .. })));

    // Granting clipboard mid-session starts the sync.
    host.service.update_permissions(&hid, Permissions::FULL).unwrap();
    eventually("both sides subscribed", || viewer.clip.subscribers() == 1 && host.clip.subscribers() == 1).await;
    viewer.clip.copy("now allowed");
    eventually("host applied", || host.clip.applied().len() == 1).await;
}

#[tokio::test]
async fn select_display_and_quality() {
    let (_server, mut viewer, mut host) = pair(password_policy(PW)).await;
    let (sink, mut frames) = frame_sink();
    let (vid, _hid) = connect_with_password(&mut viewer, &mut host).await;
    viewer.service.attach_video(&vid, sink).unwrap();

    viewer.service.select_display(&vid, 1).unwrap();
    let active = viewer
        .events
        .wait("Displays active=1", |e| match e {
            ServiceEvent::Displays { session_id, active: 1, displays } if *session_id == vid => Some(displays.len()),
            _ => None,
        })
        .await;
    assert_eq!(active, 2);
    eventually("host switched display", || host.screen.log().displays == vec![1]).await;
    let mut on_display_1 = false;
    for _ in 0..100 {
        let f = next_frame(&mut frames).await;
        if f.display == 1 {
            on_display_1 = true;
            break;
        }
    }
    assert!(on_display_1, "frames from display 1");

    // Unknown display: host answers with the unchanged list.
    viewer.service.select_display(&vid, 7).unwrap();
    viewer
        .events
        .wait("Displays still active=1", |e| {
            matches!(e, ServiceEvent::Displays { active: 1, .. }).then_some(())
        })
        .await;
    assert_eq!(host.screen.log().displays, vec![1]);

    viewer.service.set_quality(&vid, Quality::Best).unwrap();
    eventually("host switched quality", || host.screen.log().qualities == vec![Quality::Best]).await;
    let mut best = false;
    for _ in 0..100 {
        let f = next_frame(&mut frames).await;
        if f.width == width_for(Quality::Best) {
            assert!(f.keyframe, "first frame after a quality switch is a keyframe");
            best = true;
            break;
        }
    }
    assert!(best);
}

#[tokio::test]
async fn viewer_disconnects() {
    let (_server, mut viewer, mut host) = pair(password_policy(PW)).await;
    let (vid, hid) = connect_with_password(&mut viewer, &mut host).await;
    viewer.service.disconnect(&vid).unwrap();
    let v = viewer.events.state(&vid, SessionState::Closed).await;
    assert_eq!(v.reason.as_deref(), Some("Disconnected."));
    assert_eq!(v.reason_code, Some(ReasonCode::EndedByMe));
    let h = host.events.state(&hid, SessionState::Closed).await;
    assert_eq!(h.reason.as_deref(), Some("The viewer ended the session."));
    assert_eq!(h.reason_code, Some(ReasonCode::EndedByPeer));
    eventually("kill switch on close", || host.input.cancels() >= 1).await;
    eventually("capture stopped", || host.screen.log().live_streams == 0).await;

    // Ended sessions stay listed until dismissed.
    assert_eq!(viewer.service.sessions()[0].state, SessionState::Closed);
    assert!(matches!(viewer.service.send_chat(&vid, "x".into()), Err(SessionError::InvalidState(_))));
    viewer.service.disconnect(&vid).unwrap();
    assert!(viewer.service.sessions().is_empty());
    assert!(matches!(viewer.service.disconnect(&vid), Err(SessionError::NotFound(_))));
}

#[tokio::test]
async fn host_disconnects() {
    let (_server, mut viewer, mut host) = pair(password_policy(PW)).await;
    let (vid, hid) = connect_with_password(&mut viewer, &mut host).await;
    host.service.disconnect(&hid).unwrap();
    let h = host.events.state(&hid, SessionState::Closed).await;
    assert_eq!(h.reason.as_deref(), Some("You ended the session."));
    assert_eq!(h.reason_code, Some(ReasonCode::EndedByMe));
    let v = viewer.events.state(&vid, SessionState::Closed).await;
    assert_eq!(v.reason.as_deref(), Some("The remote device ended the session."));
    assert_eq!(v.reason_code, Some(ReasonCode::EndedByPeer));
    eventually("capture stopped", || host.screen.log().live_streams == 0).await;
}

#[tokio::test]
async fn peer_offline() {
    let server = TestServer::start().await;
    let mut viewer = node(&server, "Viewer", HostPolicy::default(), fast_tuning()).await;
    let offline = Identity::generate().unwrap().peer_id();
    let snap = viewer.service.connect(offline, None).unwrap();
    let f = viewer.events.state(&snap.id, SessionState::Failed).await;
    assert_eq!(f.reason.as_deref(), Some("The remote device is offline."));
    assert_eq!((f.reason_code, f.attempts_left), (Some(ReasonCode::PeerOffline), None));
    // A failed session is not "live": connecting again makes a new one.
    let again = viewer.service.connect(offline, None).unwrap();
    assert_ne!(again.id, snap.id);
}

#[tokio::test]
async fn same_peer_twice_returns_same_session() {
    let (_server, viewer, mut host) = pair(HostPolicy::default()).await;
    let a = viewer.service.connect(host.id, None).unwrap();
    let b = viewer.service.connect(host.id, None).unwrap();
    assert_eq!(a.id, b.id);
    host.events.incoming().await;
    let c = viewer.service.connect(host.id, Some("ignored".into())).unwrap();
    assert_eq!(c.id, a.id);
    assert_eq!(c.state, SessionState::AwaitingAccept);
    assert_eq!(viewer.service.sessions().len(), 1);
    // Exactly one session reached the host.
    host.events.settle(Duration::from_millis(200)).await;
    let host_sessions: std::collections::HashSet<_> = host
        .events
        .all
        .iter()
        .filter_map(|e| match e {
            ServiceEvent::SessionUpdated(s) => Some(s.id.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(host_sessions.len(), 1);
}

#[tokio::test]
async fn incoming_cancelled_when_viewer_quits_during_prompt() {
    let (_server, mut viewer, mut host) = pair(HostPolicy::default()).await;
    let snap = viewer.service.connect(host.id, None).unwrap();
    let (request_id, ..) = host.events.incoming().await;
    viewer.service.disconnect(&snap.id).unwrap();
    let cancelled = host
        .events
        .wait("IncomingCancelled", |e| match e {
            ServiceEvent::IncomingCancelled { request_id } => Some(request_id.clone()),
            _ => None,
        })
        .await;
    assert_eq!(cancelled, request_id);
    let h = host.events.state(&request_id, SessionState::Closed).await;
    assert_eq!(h.reason.as_deref(), Some("The viewer cancelled the request."));
    assert_eq!(h.reason_code, Some(ReasonCode::ViewerCancelled));
    assert!(matches!(host.service.respond_incoming(&request_id, true, None), Err(SessionError::NotFound(_))));
    let v = viewer.events.state(&snap.id, SessionState::Closed).await;
    assert_eq!(v.reason_code, Some(ReasonCode::EndedByMe));
}

#[tokio::test]
async fn capture_failure_fails_only_that_session() {
    let (_server, mut viewer, mut host) = pair(password_policy(PW)).await;
    host.screen.fail_start.store(true, std::sync::atomic::Ordering::SeqCst);
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    let h = host.events.role_state(Role::Host, SessionState::Failed).await;
    assert_eq!(h.reason.as_deref(), Some("Can't share the screen: fake capture permission denied"));
    assert_eq!(h.reason_code, Some(ReasonCode::CaptureFailed));
    let v = viewer
        .events
        .wait("viewer ended", |e| match e {
            ServiceEvent::SessionUpdated(s) if s.id == snap.id && s.state.is_ended() => Some(s.clone()),
            _ => None,
        })
        .await;
    // The host says why (Close{CaptureFailed}).
    assert_eq!(v.state, SessionState::Failed);
    assert_eq!(v.reason.as_deref(), Some("The remote device could not share its screen."));
    assert_eq!(v.reason_code, Some(ReasonCode::CaptureFailed));

    // The service is fine: the next session works.
    host.screen.fail_start.store(false, std::sync::atomic::Ordering::SeqCst);
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
}

#[tokio::test]
async fn concurrent_host_sessions() {
    let server = TestServer::start().await;
    let mut host = node(&server, "Host", password_policy(PW), fast_tuning()).await;
    let mut v1 = node(&server, "V1", HostPolicy::default(), fast_tuning()).await;
    let mut v2 = node(&server, "V2", HostPolicy::default(), fast_tuning()).await;
    let s1 = v1.service.connect(host.id, Some(PW.into())).unwrap();
    let s2 = v2.service.connect(host.id, Some(PW.into())).unwrap();
    v1.events.state(&s1.id, SessionState::Connected).await;
    v2.events.state(&s2.id, SessionState::Connected).await;
    eventually("two host sessions", || {
        host.service.sessions().iter().filter(|s| s.role == Role::Host && s.state == SessionState::Connected).count()
            == 2
    })
    .await;
    // Ending one leaves the other running.
    v1.service.disconnect(&s1.id).unwrap();
    v1.events.state(&s1.id, SessionState::Closed).await;
    v2.service.send_chat(&s2.id, "still here".into()).unwrap();
    host.events
        .wait("chat from v2", |e| matches!(e, ServiceEvent::Chat { from_me: false, text, .. } if text == "still here").then_some(()))
        .await;
}

#[tokio::test]
async fn api_errors() {
    let (_server, viewer, mut host) = pair(HostPolicy::default()).await;
    assert!(matches!(viewer.service.connect(viewer.id, None), Err(SessionError::SelfConnect)));
    assert!(matches!(viewer.service.send_chat("nope", "x".into()), Err(SessionError::NotFound(_))));
    assert!(matches!(host.service.respond_incoming("nope", true, None), Err(SessionError::NotFound(_))));

    let snap = viewer.service.connect(host.id, None).unwrap();
    let (hid, ..) = host.events.incoming().await;
    // Not connected yet / wrong role.
    assert!(matches!(viewer.service.send_input(&snap.id, vec![]), Err(SessionError::InvalidState(_))));
    assert!(matches!(viewer.service.submit_password(&snap.id, "x".into()), Err(SessionError::InvalidState(_))));
    assert!(matches!(host.service.select_display(&hid, 0), Err(SessionError::InvalidState(_))));
    host.service.respond_incoming(&hid, false, None).unwrap();

    // Offline service.
    let identity = std::sync::Arc::new(Identity::generate().unwrap());
    let cfg = ServiceConfig {
        server: "127.0.0.1:1".into(),
        identity,
        local: peer_info("Lonely"),
        host: HostPolicy::default(),
        downloads: std::env::temp_dir(),
    };
    let (lonely, _rx) = Service::start_with(cfg, Backends::none(), fast_tuning());
    assert!(matches!(lonely.connect(host.id, None), Err(SessionError::Offline)));
    lonely.shutdown();
}

#[tokio::test]
async fn shutdown_closes_sessions() {
    let (_server, mut viewer, mut host) = pair(password_policy(PW)).await;
    let (vid, hid) = connect_with_password(&mut viewer, &mut host).await;
    host.service.shutdown();
    let h = host.events.state(&hid, SessionState::Closed).await;
    assert_eq!(h.reason_code, Some(ReasonCode::EndedByMe));
    let v = viewer.events.state(&vid, SessionState::Closed).await;
    assert_eq!(v.reason_code, Some(ReasonCode::EndedByPeer));
    host.events
        .wait("offline", |e| matches!(e, ServiceEvent::NetStatus(NetStatus::Offline)).then_some(()))
        .await;
    assert!(matches!(host.service.connect(viewer.id, None), Err(SessionError::InvalidState(_))));
}
