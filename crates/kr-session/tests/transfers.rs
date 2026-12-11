//! File transfer (ARCHITECTURE §3.1): two `Service`s with fake backends and
//! temporary download folders against an in-process kr-server.

mod common;

use std::path::{Path, PathBuf};
use std::time::Duration;

use common::*;
use kr_net::{SecureChannel, SessionMsg, open_viewer_channel};
use kr_proto::session::AuthResult;
use kr_session::*;

const PW: &str = "transfer pass";

struct Pair {
    _server: TestServer,
    viewer: Node,
    host: Node,
    /// Viewer session id.
    vid: String,
    /// Host session id.
    hid: String,
}

/// A viewer connected (with the password) to a host using `policy`.
async fn pair_with(policy: HostPolicy, tuning: Tuning) -> Pair {
    let server = TestServer::start().await;
    let mut host = node(&server, "Host Mac", policy, tuning.clone()).await;
    let mut viewer = node(&server, "Viewer PC", HostPolicy::default(), tuning).await;
    let snap = viewer.service.connect(host.id, Some(PW.into())).unwrap();
    viewer.events.state(&snap.id, SessionState::Connected).await;
    let h = host.events.role_state(Role::Host, SessionState::Connected).await;
    Pair { _server: server, viewer, host, vid: snap.id, hid: h.id }
}

async fn pair() -> Pair {
    pair_with(password_policy(PW), fast_tuning()).await
}

/// One small chunk in flight at a time: slow enough to act mid-transfer.
fn slow_tuning() -> Tuning {
    Tuning { file_chunk_size: 256, file_window: 256, ..fast_tuning() }
}

/// Size of the files the slow tests interrupt.
const BIG: usize = 8 * 1024 * 1024;

/// Deterministic pseudo-random bytes (xorshift64*).
fn random_bytes(len: usize, seed: u64) -> Vec<u8> {
    let mut x = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let mut out = Vec::with_capacity(len + 8);
    while out.len() < len {
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        out.extend_from_slice(&x.wrapping_mul(0x2545_F491_4F6C_DD1D).to_le_bytes());
    }
    out.truncate(len);
    out
}

fn write_file(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join(name);
    std::fs::write(&path, data).unwrap();
    path
}

/// File names in `dir`, sorted (empty if it does not exist).
fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = match std::fs::read_dir(dir) {
        Ok(entries) => entries.map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect(),
        Err(_) => Vec::new(),
    };
    names.sort();
    names
}

fn part_files(dir: &Path) -> Vec<String> {
    names_in(dir).into_iter().filter(|n| n.ends_with(".part")).collect()
}

/// The next (not yet consumed) `Transfer` event matching `f`.
async fn transfer(events: &mut Events, what: &str, f: impl Fn(&TransferInfo) -> bool) -> TransferInfo {
    events
        .wait(what, |e| match e {
            ServiceEvent::Transfer(t) if f(t) => Some(t.clone()),
            _ => None,
        })
        .await
}

fn is(t: &TransferInfo, id: TransferId, state: TransferState) -> bool {
    t.transfer_id == id && t.state == state
}

/// Some bytes of `id` have moved, but not all.
fn mid_way(t: &TransferInfo, id: TransferId) -> bool {
    is(t, id, TransferState::Active) && t.transferred > 0 && t.transferred < t.size
}

#[tokio::test]
async fn viewer_sends_a_file_to_the_host() {
    let mut p = pair().await;
    let src = tempfile::tempdir().unwrap();
    let data = random_bytes(3 * 1024 * 1024 + 123, 1);
    let path = write_file(src.path(), "report.pdf", &data);

    assert_eq!(p.viewer.service.send_files(&p.vid, vec![]).unwrap(), vec![], "allowed; nothing sent");
    let sent = p.viewer.service.send_files(&p.vid, vec![path]).unwrap();
    assert_eq!(sent.len(), 1);
    let t = sent[0].clone();
    assert_eq!((t.direction, t.state, t.reason), (TransferDirection::Send, TransferState::Waiting, None));
    assert_eq!((t.name.as_str(), t.size, t.transferred), ("report.pdf", data.len() as u64, 0));
    assert_eq!(t.session_id, p.vid);
    assert_eq!(t.transfer_id % 2, 1, "viewer ids are odd");
    let id = t.transfer_id;

    // Sender: created (= what send_files returned), active, done.
    assert_eq!(transfer(&mut p.viewer.events, "send created", |x| x.transfer_id == id).await, t);
    transfer(&mut p.viewer.events, "send active", |x| is(x, id, TransferState::Active)).await;
    let done = transfer(&mut p.viewer.events, "send done", |x| is(x, id, TransferState::Done)).await;
    assert_eq!((done.transferred, done.reason, done.saved_path), (data.len() as u64, None, None));

    // Receiver: offered (waiting), active, done and saved byte for byte.
    let offered = transfer(&mut p.host.events, "receive created", |x| x.transfer_id == id).await;
    assert_eq!((offered.direction, offered.state), (TransferDirection::Receive, TransferState::Waiting));
    assert_eq!((offered.name.as_str(), offered.size, offered.session_id.as_str()), ("report.pdf", t.size, &*p.hid));
    transfer(&mut p.host.events, "receive active", |x| is(x, id, TransferState::Active)).await;
    let got = transfer(&mut p.host.events, "receive done", |x| is(x, id, TransferState::Done)).await;
    let saved = got.saved_path.clone().expect("saved path");
    assert_eq!(saved, p.host.downloads_dir().join("report.pdf"));
    assert_eq!(got.transferred, data.len() as u64);
    assert!(std::fs::read(&saved).unwrap() == data, "byte-identical");
    assert_eq!(names_in(&p.host.downloads_dir()), vec!["report.pdf"], "no .part left");

    assert_eq!(p.host.service.received_file(&p.hid, id), Some(saved));
    assert_eq!(p.viewer.service.received_file(&p.vid, id), None, "sent, not received");
    assert_eq!(p.host.service.received_file(&p.hid, id + 2), None);
    assert!(names_in(&p.viewer.downloads_dir()).is_empty());
    // Cancelling a finished transfer changes nothing; unknown ids are NotFound.
    p.viewer.service.cancel_transfer(&p.vid, id).unwrap();
    assert!(matches!(p.viewer.service.cancel_transfer(&p.vid, 999), Err(SessionError::NotFound(_))));
    assert!(matches!(p.viewer.service.cancel_transfer("nope", id), Err(SessionError::NotFound(_))));
}

#[tokio::test]
async fn host_sends_a_file_to_the_viewer() {
    let mut p = pair().await;
    let src = tempfile::tempdir().unwrap();
    let data = random_bytes(2 * 1024 * 1024 + 7, 2);
    let path = write_file(src.path(), "photo.jpg", &data);

    let t = p.host.service.send_files(&p.hid, vec![path]).unwrap().remove(0);
    assert_eq!(t.transfer_id % 2, 0, "host ids are even");
    let id = t.transfer_id;
    transfer(&mut p.host.events, "send done", |x| is(x, id, TransferState::Done)).await;
    let got = transfer(&mut p.viewer.events, "receive done", |x| is(x, id, TransferState::Done)).await;
    assert_eq!(got.direction, TransferDirection::Receive);
    assert_eq!(got.session_id, p.vid);
    let saved = got.saved_path.unwrap();
    assert_eq!(saved, p.viewer.downloads_dir().join("photo.jpg"));
    assert!(std::fs::read(&saved).unwrap() == data, "byte-identical");
    assert_eq!(p.viewer.service.received_file(&p.vid, id), Some(saved));
    assert!(names_in(&p.host.downloads_dir()).is_empty());
}

#[tokio::test]
async fn name_collisions_get_a_number_and_files_go_one_at_a_time() {
    let mut p = pair().await;
    let downloads = p.host.downloads_dir();
    write_file(&downloads, "report.pdf", b"older");
    let src = tempfile::tempdir().unwrap();
    let (a, b) = (random_bytes(300_000, 3), random_bytes(200_000, 4));
    let pa = write_file(&src.path().join("a"), "report.pdf", &a);
    let pb = write_file(&src.path().join("b"), "report.pdf", &b);

    let sent = p.viewer.service.send_files(&p.vid, vec![pa, pb]).unwrap();
    let (ia, ib) = (sent[0].transfer_id, sent[1].transfer_id);
    assert_eq!((ia, ib), (1, 3));
    assert!(sent.iter().all(|t| t.state == TransferState::Waiting));

    let ga = transfer(&mut p.host.events, "first saved", |x| is(x, ia, TransferState::Done)).await;
    let gb = transfer(&mut p.host.events, "second saved", |x| is(x, ib, TransferState::Done)).await;
    assert_eq!(ga.saved_path, Some(downloads.join("report (1).pdf")));
    assert_eq!(gb.saved_path, Some(downloads.join("report (2).pdf")));
    assert_eq!((ga.name.as_str(), gb.name.as_str()), ("report.pdf", "report.pdf"));
    assert_eq!(std::fs::read(downloads.join("report.pdf")).unwrap(), b"older", "existing file untouched");
    assert!(std::fs::read(downloads.join("report (1).pdf")).unwrap() == a);
    assert!(std::fs::read(downloads.join("report (2).pdf")).unwrap() == b);
    assert_eq!(names_in(&downloads), vec!["report (1).pdf", "report (2).pdf", "report.pdf"]);

    // The second file only started once the first was done.
    transfer(&mut p.viewer.events, "second sent", |x| is(x, ib, TransferState::Done)).await;
    let all = &p.viewer.events.all;
    let pos = |f: &dyn Fn(&TransferInfo) -> bool| {
        all.iter().position(|e| matches!(e, ServiceEvent::Transfer(t) if f(t))).expect("event")
    };
    assert!(pos(&|t| is(t, ia, TransferState::Done)) < pos(&|t| is(t, ib, TransferState::Active)));
}

#[tokio::test]
async fn receiver_cancels_mid_way() {
    let mut p = pair_with(password_policy(PW), slow_tuning()).await;
    let src = tempfile::tempdir().unwrap();
    let path = write_file(src.path(), "big.bin", &random_bytes(BIG, 5));
    let id = p.viewer.service.send_files(&p.vid, vec![path]).unwrap()[0].transfer_id;

    transfer(&mut p.host.events, "receive progress", |x| mid_way(x, id)).await;
    assert_eq!(part_files(&p.host.downloads_dir()).len(), 1, "data goes to a .part file");
    p.host.service.cancel_transfer(&p.hid, id).unwrap();

    let h = transfer(&mut p.host.events, "receive cancelled", |x| is(x, id, TransferState::Cancelled)).await;
    assert_eq!(h.reason, Some(TransferReason::Cancelled));
    assert!(h.transferred < h.size && h.saved_path.is_none());
    let v = transfer(&mut p.viewer.events, "send cancelled", |x| is(x, id, TransferState::Cancelled)).await;
    assert_eq!(v.reason, Some(TransferReason::PeerCancelled));
    let dir = p.host.downloads_dir();
    eventually(".part deleted", || names_in(&dir).is_empty()).await;
    assert_eq!(p.host.service.received_file(&p.hid, id), None);

    // The session carries on: the next file goes through.
    let small = write_file(src.path(), "small.txt", b"still here");
    let id2 = p.viewer.service.send_files(&p.vid, vec![small]).unwrap()[0].transfer_id;
    let got = transfer(&mut p.host.events, "next file", |x| is(x, id2, TransferState::Done)).await;
    assert_eq!(std::fs::read(got.saved_path.unwrap()).unwrap(), b"still here");
}

#[tokio::test]
async fn sender_cancels_mid_way_and_while_waiting() {
    let mut p = pair_with(password_policy(PW), slow_tuning()).await;
    let src = tempfile::tempdir().unwrap();
    let big = write_file(src.path(), "big.bin", &random_bytes(BIG, 6));
    let queued = write_file(src.path(), "queued.txt", b"never sent");
    let sent = p.viewer.service.send_files(&p.vid, vec![big, queued]).unwrap();
    let (id, queued_id) = (sent[0].transfer_id, sent[1].transfer_id);

    // A waiting file is cancelled without the receiver ever hearing of it.
    p.viewer.service.cancel_transfer(&p.vid, queued_id).unwrap();
    let q = transfer(&mut p.viewer.events, "queued cancelled", |x| is(x, queued_id, TransferState::Cancelled)).await;
    assert_eq!((q.reason, q.transferred), (Some(TransferReason::Cancelled), 0));

    transfer(&mut p.viewer.events, "send progress", |x| mid_way(x, id)).await;
    p.viewer.service.cancel_transfer(&p.vid, id).unwrap();
    let v = transfer(&mut p.viewer.events, "send cancelled", |x| is(x, id, TransferState::Cancelled)).await;
    assert_eq!(v.reason, Some(TransferReason::Cancelled));
    let h = transfer(&mut p.host.events, "receive cancelled", |x| is(x, id, TransferState::Cancelled)).await;
    assert_eq!(h.reason, Some(TransferReason::PeerCancelled));
    let dir = p.host.downloads_dir();
    eventually(".part deleted", || names_in(&dir).is_empty()).await;

    p.host.events.settle(Duration::from_millis(200)).await;
    assert!(
        !p.host.events.any(|e| matches!(e, ServiceEvent::Transfer(t) if t.transfer_id == queued_id)),
        "the receiver never saw the cancelled waiting file"
    );
}

#[tokio::test]
async fn revoking_file_transfer_stops_every_transfer() {
    let mut p = pair_with(password_policy(PW), slow_tuning()).await;
    let src = tempfile::tempdir().unwrap();
    let path = write_file(src.path(), "big.bin", &random_bytes(BIG, 7));
    let id = p.viewer.service.send_files(&p.vid, vec![path.clone()]).unwrap()[0].transfer_id;
    transfer(&mut p.host.events, "receive progress", |x| mid_way(x, id)).await;

    let no_files = Permissions { file_transfer: false, ..Permissions::FULL };
    p.host.service.update_permissions(&p.hid, no_files).unwrap();
    let h = transfer(&mut p.host.events, "host stopped", |x| is(x, id, TransferState::Failed)).await;
    assert_eq!(h.reason, Some(TransferReason::NotAllowed));
    let v = transfer(&mut p.viewer.events, "viewer stopped", |x| is(x, id, TransferState::Failed)).await;
    assert_eq!(v.reason, Some(TransferReason::NotAllowed));
    let dir = p.host.downloads_dir();
    eventually(".part deleted", || names_in(&dir).is_empty()).await;

    // Neither side may send any more.
    let vid = p.vid.clone();
    p.viewer
        .events
        .wait("viewer sees the revoke", |e| match e {
            ServiceEvent::SessionUpdated(s) if s.id == vid && s.granted == Some(no_files) => Some(()),
            _ => None,
        })
        .await;
    assert!(matches!(p.viewer.service.send_files(&p.vid, vec![path.clone()]), Err(SessionError::InvalidState(_))));
    assert!(matches!(p.host.service.send_files(&p.hid, vec![path]), Err(SessionError::InvalidState(_))));
}

#[tokio::test]
async fn send_files_needs_the_permission() {
    let mut policy = password_policy(PW);
    policy.default_permissions = Permissions { file_transfer: false, ..Permissions::FULL };
    let mut p = pair_with(policy, fast_tuning()).await;
    let src = tempfile::tempdir().unwrap();
    let path = write_file(src.path(), "a.txt", b"a");

    let err = p.viewer.service.send_files(&p.vid, vec![path.clone()]).unwrap_err();
    assert!(matches!(&err, SessionError::InvalidState(m) if m.contains("file transfer")), "{err}");
    // An empty list is the same check, sending nothing.
    assert!(matches!(p.viewer.service.send_files(&p.vid, vec![]), Err(SessionError::InvalidState(_))));
    assert!(matches!(p.host.service.send_files(&p.hid, vec![path.clone()]), Err(SessionError::InvalidState(_))));
    assert!(matches!(p.viewer.service.send_files("nope", vec![path.clone()]), Err(SessionError::NotFound(_))));

    // Not connected any more.
    p.viewer.service.disconnect(&p.vid).unwrap();
    p.viewer.events.state(&p.vid, SessionState::Closed).await;
    assert!(matches!(p.viewer.service.send_files(&p.vid, vec![path]), Err(SessionError::InvalidState(_))));
    assert!(!p.viewer.events.any(|e| matches!(e, ServiceEvent::Transfer(_))));
    assert!(!p.host.events.any(|e| matches!(e, ServiceEvent::Transfer(_))));
}

#[tokio::test]
async fn folders_and_unreadable_paths_fail_at_once() {
    let mut p = pair().await;
    let src = tempfile::tempdir().unwrap();
    let folder = src.path().join("Photos");
    std::fs::create_dir(&folder).unwrap();
    let missing = src.path().join("missing.txt");
    let empty = write_file(src.path(), "empty.txt", b"");
    let ok = write_file(src.path(), "ok.txt", b"hello");

    let paths = vec![folder, missing, PathBuf::from("relative.txt"), empty, ok];
    let sent = p.viewer.service.send_files(&p.vid, paths).unwrap();
    let summary: Vec<(u32, &str, TransferState, Option<TransferReason>)> =
        sent.iter().map(|t| (t.transfer_id, t.name.as_str(), t.state, t.reason)).collect();
    use TransferReason as R;
    use TransferState as S;
    assert_eq!(
        summary,
        vec![
            (1, "Photos", S::Failed, Some(R::Folder)),
            (3, "missing.txt", S::Failed, Some(R::ReadFailed)),
            (5, "relative.txt", S::Failed, Some(R::ReadFailed)),
            (7, "empty.txt", S::Waiting, None),
            (9, "ok.txt", S::Waiting, None),
        ]
    );
    // Each one was announced as it was created.
    for t in &sent {
        assert_eq!(&transfer(&mut p.viewer.events, "created", |x| x.transfer_id == t.transfer_id).await, t);
    }

    let empty = transfer(&mut p.host.events, "empty file saved", |x| is(x, 7, TransferState::Done)).await;
    assert_eq!(std::fs::read(empty.saved_path.unwrap()).unwrap(), b"");
    let ok = transfer(&mut p.host.events, "file saved", |x| is(x, 9, TransferState::Done)).await;
    assert_eq!(std::fs::read(ok.saved_path.unwrap()).unwrap(), b"hello");
    assert!(
        !p.host.events.any(|e| matches!(e, ServiceEvent::Transfer(t) if t.transfer_id < 7)),
        "refused paths never reach the peer"
    );
}

#[tokio::test]
async fn session_end_fails_unfinished_transfers() {
    let mut p = pair_with(password_policy(PW), slow_tuning()).await;
    let src = tempfile::tempdir().unwrap();
    let up = write_file(src.path(), "up.bin", &random_bytes(BIG, 8));
    let down = write_file(src.path(), "down.bin", &random_bytes(BIG, 9));
    let up_id = p.viewer.service.send_files(&p.vid, vec![up]).unwrap()[0].transfer_id;
    let down_id = p.host.service.send_files(&p.hid, vec![down]).unwrap()[0].transfer_id;
    transfer(&mut p.host.events, "upload progress", |x| mid_way(x, up_id)).await;
    transfer(&mut p.viewer.events, "download progress", |x| mid_way(x, down_id)).await;

    p.viewer.service.disconnect(&p.vid).unwrap();
    for (events, who) in [(&mut p.viewer.events, "viewer"), (&mut p.host.events, "host")] {
        for id in [up_id, down_id] {
            let t = transfer(events, &format!("{who}: {id} lost"), |x| is(x, id, TransferState::Failed)).await;
            assert_eq!(t.reason, Some(TransferReason::ConnectionLost), "{who} {id}");
        }
    }
    let (hd, vd) = (p.host.downloads_dir(), p.viewer.downloads_dir());
    eventually("no .part left", || names_in(&hd).is_empty() && names_in(&vd).is_empty()).await;
    assert_eq!(p.viewer.service.received_file(&p.vid, down_id), None);
    // A later cancel of a lost transfer is a no-op.
    p.viewer.service.cancel_transfer(&p.vid, up_id).unwrap();
}

// ------------------------------------------------------------------ wire rules (hand-driven viewer)

/// A host that grants file transfer only (no video to wade through).
fn files_only_host() -> HostPolicy {
    let mut policy = password_policy(PW);
    policy.default_permissions = Permissions { file_transfer: true, ..NOTHING };
    policy
}

const NOTHING: Permissions = Permissions { view: false, control_input: false, clipboard: false, file_transfer: false };

/// A raw kr-net viewer, authenticated with the password.
async fn raw_viewer(server: &TestServer, host: PeerId) -> (SecureChannel, RawPeer, Permissions) {
    let peer = raw_peer(server).await;
    let offer = peer.rdv.connect(host).await.unwrap();
    let mut ch = open_viewer_channel(&offer, &peer.identity).await.unwrap();
    ch.send(&SessionMsg::ViewerHello(peer_info("Raw viewer"))).await.unwrap();
    assert!(matches!(recv(&mut ch).await, SessionMsg::HostHello { .. }));
    ch.send(&SessionMsg::AuthRequest { password: Some(PW.into()), requested: Permissions::FULL }).await.unwrap();
    let granted = match recv(&mut ch).await {
        SessionMsg::AuthResult(AuthResult::Accepted { granted }) => granted,
        other => panic!("expected Accepted, got {other:?}"),
    };
    (ch, peer, granted)
}

/// Next file transfer message from the host (Pings answered, others skipped).
async fn next_file_msg(ch: &mut SecureChannel) -> SessionMsg {
    loop {
        let m = recv(ch).await;
        if matches!(
            m,
            SessionMsg::FileOffer { .. }
                | SessionMsg::FileAccept { .. }
                | SessionMsg::FileChunk { .. }
                | SessionMsg::FileAck { .. }
                | SessionMsg::FileDone { .. }
                | SessionMsg::FileCancel { .. }
        ) {
            return m;
        }
    }
}

fn cancel(id: u32, reason: &str) -> SessionMsg {
    SessionMsg::FileCancel { transfer_id: id, reason: reason.into() }
}

async fn send_all(ch: &mut SecureChannel, msgs: Vec<SessionMsg>) {
    for m in msgs {
        ch.send(&m).await.unwrap();
    }
}

#[tokio::test]
async fn host_enforces_the_receiver_rules() {
    let server = TestServer::start().await;
    let mut host = node(&server, "Host", files_only_host(), fast_tuning()).await;
    let (mut ch, _peer, granted) = raw_viewer(&server, host.id).await;
    assert!(granted.file_transfer && !granted.view);
    let offer = |id: u32, name: &str, size: u64| SessionMsg::FileOffer { transfer_id: id, name: name.into(), size };
    let chunk =
        |id: u32, offset: u64, data: &[u8]| SessionMsg::FileChunk { transfer_id: id, offset, data: data.to_vec() };
    let downloads = host.downloads_dir();

    // A path-like name is cleaned; bytes are acknowledged once written.
    ch.send(&offer(1, "../../evil/x.txt", 10)).await.unwrap();
    assert_eq!(next_file_msg(&mut ch).await, SessionMsg::FileAccept { transfer_id: 1 });
    let t = transfer(&mut host.events, "offer 1", |x| x.transfer_id == 1).await;
    assert_eq!((t.name.as_str(), t.direction), ("x.txt", TransferDirection::Receive));
    assert_eq!(part_files(&downloads).len(), 1);
    ch.send(&chunk(1, 0, b"abcd")).await.unwrap();
    assert_eq!(next_file_msg(&mut ch).await, SessionMsg::FileAck { transfer_id: 1, received: 4 });
    // A gap in the offsets: invalid, and the .part file goes.
    ch.send(&chunk(1, 6, b"gh")).await.unwrap();
    assert_eq!(next_file_msg(&mut ch).await, cancel(1, "invalid"));
    let t = transfer(&mut host.events, "1 invalid", |x| is(x, 1, TransferState::Failed)).await;
    assert_eq!(t.reason, Some(TransferReason::Invalid));
    eventually(".part deleted", || part_files(&downloads).is_empty()).await;
    // Chunks of a finished transfer are ignored (they may be in flight after a cancel).
    ch.send(&chunk(1, 4, b"ef")).await.unwrap();

    // Offers that break the rules are refused without a transfer being created.
    send_all(&mut ch, vec![offer(3, "big.iso", (64 << 30) + 1), offer(5, "", 1), offer(1, "again.txt", 1)]).await;
    assert_eq!(next_file_msg(&mut ch).await, cancel(3, "invalid"), "over 64 GiB");
    assert_eq!(next_file_msg(&mut ch).await, cancel(5, "invalid"), "empty name");
    assert_eq!(next_file_msg(&mut ch).await, cancel(1, "invalid"), "reused id");

    // At most four files coming in at once.
    let four = vec![offer(7, "a", 100), offer(9, "b", 100), offer(11, "c", 100), offer(13, "..\\..\\CON.txt", 5)];
    send_all(&mut ch, four).await;
    // (Each writer creates its file on its own thread: accepts come in any order.)
    let mut accepted = Vec::new();
    for _ in 0..4 {
        match next_file_msg(&mut ch).await {
            SessionMsg::FileAccept { transfer_id } => accepted.push(transfer_id),
            other => panic!("expected FileAccept, got {other:?}"),
        }
    }
    accepted.sort_unstable();
    assert_eq!(accepted, vec![7, 9, 11, 13]);
    ch.send(&offer(15, "e", 1)).await.unwrap();
    assert_eq!(next_file_msg(&mut ch).await, cancel(15, "too_many"));

    // A chunk larger than 256 KiB, a chunk past the size, FileDone too early.
    send_all(&mut ch, vec![chunk(7, 0, &vec![0; 256 * 1024 + 1]), chunk(9, 0, &[0; 101])]).await;
    assert_eq!(next_file_msg(&mut ch).await, cancel(7, "invalid"), "chunk over 256 KiB");
    assert_eq!(next_file_msg(&mut ch).await, cancel(9, "invalid"), "past the size");
    send_all(&mut ch, vec![chunk(11, 0, &[1; 50])]).await;
    assert_eq!(next_file_msg(&mut ch).await, SessionMsg::FileAck { transfer_id: 11, received: 50 });
    ch.send(&SessionMsg::FileDone { transfer_id: 11 }).await.unwrap();
    assert_eq!(next_file_msg(&mut ch).await, cancel(11, "invalid"), "done before every byte");

    // The sender cancelling; then a complete file under a device name.
    send_all(&mut ch, vec![chunk(13, 0, b"hello"), SessionMsg::FileDone { transfer_id: 13 }]).await;
    assert_eq!(next_file_msg(&mut ch).await, SessionMsg::FileAck { transfer_id: 13, received: 5 });
    assert_eq!(next_file_msg(&mut ch).await, SessionMsg::FileDone { transfer_id: 13 });
    let t = transfer(&mut host.events, "13 saved", |x| is(x, 13, TransferState::Done)).await;
    assert_eq!(t.saved_path, Some(downloads.join("_CON.txt")));
    assert_eq!(std::fs::read(downloads.join("_CON.txt")).unwrap(), b"hello");
    for (id, state) in [(7, TransferState::Failed), (9, TransferState::Failed), (11, TransferState::Failed)] {
        let t = transfer(&mut host.events, "failed", |x| is(x, id, state)).await;
        assert_eq!(t.reason, Some(TransferReason::Invalid));
    }

    // Unknown ids and ids from the host's own (even) range: no answer, no harm.
    send_all(&mut ch, vec![chunk(99, 0, b"x"), offer(2, "even.txt", 1), cancel(77, "weird")]).await;
    // Unknown cancel codes count as "invalid".
    ch.send(&offer(17, "f", 10)).await.unwrap();
    assert_eq!(next_file_msg(&mut ch).await, SessionMsg::FileAccept { transfer_id: 17 });
    ch.send(&cancel(17, "no_such_code")).await.unwrap();
    let t = transfer(&mut host.events, "17 stopped", |x| is(x, 17, TransferState::Failed)).await;
    assert_eq!(t.reason, Some(TransferReason::Invalid));
    eventually("only the saved file is left", || names_in(&downloads) == vec!["_CON.txt"]).await;
    let rest = collect(&mut ch, Duration::from_millis(200)).await;
    assert!(rest.is_empty(), "nothing else was answered: {rest:?}");
    assert!(!host.events.any(|e| matches!(e, ServiceEvent::Transfer(t) if [2, 3, 5, 15, 99].contains(&t.transfer_id))));
    let hid = host.service.sessions()[0].id.clone();
    assert_eq!(host.service.sessions()[0].state, SessionState::Connected, "never a session error");
    assert_eq!(host.service.received_file(&hid, 13), Some(downloads.join("_CON.txt")));
}

#[tokio::test]
async fn host_limits_offers_per_minute_and_refuses_without_the_grant() {
    let server = TestServer::start().await;
    let mut policy = password_policy(PW);
    policy.default_permissions = NOTHING;
    let host = node(&server, "Host", policy, fast_tuning()).await;
    let (mut ch, _peer, granted) = raw_viewer(&server, host.id).await;
    assert!(!granted.file_transfer);
    let offers = (0..31).map(|i| SessionMsg::FileOffer { transfer_id: 2 * i + 1, name: "a".into(), size: 1 });
    send_all(&mut ch, offers.collect()).await;
    for i in 0..30 {
        assert_eq!(next_file_msg(&mut ch).await, cancel(2 * i + 1, "not_allowed"));
    }
    assert_eq!(next_file_msg(&mut ch).await, cancel(61, "too_many"), "the 31st offer within a minute");
    assert!(part_files(&host.downloads_dir()).is_empty());
}

#[tokio::test]
async fn host_sender_keeps_512_kib_in_flight() {
    let server = TestServer::start().await;
    let mut host = node(&server, "Host", files_only_host(), fast_tuning()).await;
    let (mut ch, _peer, _) = raw_viewer(&server, host.id).await;
    let hid = host.events.role_state(Role::Host, SessionState::Connected).await.id;
    let src = tempfile::tempdir().unwrap();
    let data = random_bytes(1024 * 1024 + 1000, 10);
    let path = write_file(src.path(), "big.bin", &data);
    let id = host.service.send_files(&hid, vec![path]).unwrap()[0].transfer_id;

    assert_eq!(
        next_file_msg(&mut ch).await,
        SessionMsg::FileOffer { transfer_id: id, name: "big.bin".into(), size: data.len() as u64 }
    );
    ch.send(&SessionMsg::FileAccept { transfer_id: id }).await.unwrap();
    // Without acknowledgements: exactly 512 KiB, in 64 KiB chunks.
    let mut got = Vec::new();
    let chunks = |msgs: Vec<SessionMsg>, got: &mut Vec<u8>| {
        let mut sizes = Vec::new();
        for m in msgs {
            if let SessionMsg::FileChunk { transfer_id, offset, data } = m {
                assert_eq!((transfer_id, offset), (id, got.len() as u64), "contiguous");
                sizes.push(data.len());
                got.extend_from_slice(&data);
            }
        }
        sizes
    };
    assert_eq!(chunks(collect(&mut ch, Duration::from_millis(400)).await, &mut got), vec![64 * 1024; 8]);
    // One chunk acknowledged: one more chunk.
    ch.send(&SessionMsg::FileAck { transfer_id: id, received: 64 * 1024 }).await.unwrap();
    assert_eq!(chunks(collect(&mut ch, Duration::from_millis(300)).await, &mut got), vec![64 * 1024]);
    // Everything acknowledged as it comes: the rest, then FileDone.
    let mut done = false;
    while !done {
        ch.send(&SessionMsg::FileAck { transfer_id: id, received: got.len() as u64 }).await.unwrap();
        match next_file_msg(&mut ch).await {
            SessionMsg::FileChunk { offset, data, .. } => {
                assert_eq!(offset, got.len() as u64);
                got.extend_from_slice(&data);
            }
            SessionMsg::FileDone { transfer_id } => done = transfer_id == id,
            other => panic!("unexpected {other:?}"),
        }
    }
    assert!(got == data, "byte-identical");
    // Still waiting for the receiver to confirm it saved the file.
    let t = transfer(&mut host.events, "active", |x| is(x, id, TransferState::Active)).await;
    assert_eq!(t.state, TransferState::Active);
    ch.send(&SessionMsg::FileDone { transfer_id: id }).await.unwrap();
    let t = transfer(&mut host.events, "sent", |x| is(x, id, TransferState::Done)).await;
    assert_eq!(t.transferred, data.len() as u64);

    // An acknowledgement for bytes never sent breaks the rules.
    let small = write_file(src.path(), "small.bin", &[5; 10]);
    let id2 = host.service.send_files(&hid, vec![small]).unwrap()[0].transfer_id;
    assert!(matches!(next_file_msg(&mut ch).await, SessionMsg::FileOffer { transfer_id, .. } if transfer_id == id2));
    send_all(&mut ch, vec![SessionMsg::FileAccept { transfer_id: id2 }]).await;
    assert!(matches!(next_file_msg(&mut ch).await, SessionMsg::FileChunk { transfer_id, .. } if transfer_id == id2));
    assert_eq!(next_file_msg(&mut ch).await, SessionMsg::FileDone { transfer_id: id2 }, "10 bytes: all sent");
    ch.send(&SessionMsg::FileAck { transfer_id: id2, received: 11 }).await.unwrap();
    assert_eq!(next_file_msg(&mut ch).await, cancel(id2, "invalid"));
    let t = transfer(&mut host.events, "invalid ack", |x| is(x, id2, TransferState::Failed)).await;
    assert_eq!(t.reason, Some(TransferReason::Invalid));
}
