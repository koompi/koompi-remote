//! Shared fixtures: in-process kr-server, fake backends, event helpers.
#![allow(dead_code)]

use std::collections::VecDeque;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::future::BoxFuture;
use kr_server::{RateLimit, Server, ServerConfig};
use kr_session::*;
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;
use tokio::time::timeout;

use kr_net::{RendezvousEvent, RendezvousHandle, SecureChannel, SessionMsg, spawn_rendezvous_with};

pub const WAIT: Duration = Duration::from_secs(10);

pub fn init_tracing() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .with_test_writer()
        .try_init();
}

// ------------------------------------------------------------------ server

pub struct TestServer {
    pub rendezvous: SocketAddr,
    task: JoinHandle<()>,
}

impl TestServer {
    pub async fn start() -> Self {
        Self::start_with(|_| {}).await
    }

    /// Like [`TestServer::start`], with `f` adjusting the server config.
    pub async fn start_with(f: impl FnOnce(&mut ServerConfig)) -> Self {
        init_tracing();
        let mut cfg = ServerConfig {
            rendezvous_addr: "127.0.0.1:0".parse().unwrap(),
            relay_addr: "127.0.0.1:0".parse().unwrap(),
            conn_rate: RateLimit::UNLIMITED,
            connect_rate: RateLimit::UNLIMITED,
            ..ServerConfig::default()
        };
        f(&mut cfg);
        let server = Server::bind(cfg).await.expect("bind");
        let rendezvous = server.rendezvous_addr();
        let task = tokio::spawn(server.run());
        Self { rendezvous, task }
    }

    pub fn addr(&self) -> String {
        self.rendezvous.to_string()
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub fn fast_tuning() -> Tuning {
    Tuning {
        rendezvous: RendezvousConfig {
            backoff_min: Duration::from_millis(50),
            backoff_max: Duration::from_millis(400),
            ..RendezvousConfig::default()
        },
        ..Tuning::default()
    }
}

// ------------------------------------------------------------------ fake screen

#[derive(Debug, Default)]
pub struct ScreenLog {
    pub starts: Vec<(u32, Quality)>,
    pub qualities: Vec<Quality>,
    pub displays: Vec<u32>,
    pub keyframe_requests: u32,
    pub produced: u64,
    pub live_streams: i32,
}

/// Two synthetic displays; frames every `interval`.
pub struct FakeScreen {
    pub log: Arc<Mutex<ScreenLog>>,
    pub fail_start: AtomicBool,
    pub interval: Duration,
}

impl FakeScreen {
    pub fn new() -> Self {
        Self { log: Arc::default(), fail_start: AtomicBool::new(false), interval: Duration::from_millis(10) }
    }
    pub fn log(&self) -> std::sync::MutexGuard<'_, ScreenLog> {
        self.log.lock().unwrap()
    }
}

pub fn fake_displays() -> Vec<DisplayInfo> {
    vec![
        DisplayInfo { index: 0, name: "Main".into(), width: 1920, height: 1080, scale_milli: 1000, primary: true },
        DisplayInfo { index: 1, name: "Side".into(), width: 1280, height: 1024, scale_milli: 1000, primary: false },
    ]
}

impl ScreenBackend for FakeScreen {
    fn displays(&self) -> Result<Vec<DisplayInfo>> {
        Ok(fake_displays())
    }
    fn start(&self, display: u32, quality: Quality) -> Result<Box<dyn FrameStream>> {
        if self.fail_start.load(Ordering::SeqCst) {
            return Err(SessionError::Media("fake capture permission denied".into()));
        }
        let mut log = self.log();
        log.starts.push((display, quality));
        log.live_streams += 1;
        Ok(Box::new(FakeStream {
            log: self.log.clone(),
            display: AtomicU32::new(display),
            quality: Mutex::new(quality),
            want_key: AtomicBool::new(true),
            seq: 0,
            interval: self.interval,
        }))
    }
}

struct FakeStream {
    log: Arc<Mutex<ScreenLog>>,
    display: AtomicU32,
    quality: Mutex<Quality>,
    want_key: AtomicBool,
    seq: u64,
    interval: Duration,
}

pub fn width_for(q: Quality) -> u32 {
    match q {
        Quality::Speed => 640,
        Quality::Balanced => 800,
        Quality::Best => 1024,
    }
}

impl FrameStream for FakeStream {
    fn next_frame(&mut self) -> BoxFuture<'_, Result<Option<VideoFrame>>> {
        Box::pin(async move {
            // Cancel-safe: nothing changes before the sleep completes.
            tokio::time::sleep(self.interval).await;
            self.seq += 1;
            let keyframe = self.want_key.swap(false, Ordering::SeqCst);
            let width = width_for(*self.quality.lock().unwrap());
            self.log.lock().unwrap().produced += 1;
            Ok(Some(VideoFrame {
                seq: self.seq,
                display: self.display.load(Ordering::SeqCst),
                width,
                height: width * 9 / 16,
                codec: VideoCodec::Jpeg,
                keyframe,
                captured_ms: 1_700_000_000_000 + self.seq,
                rects: vec![FrameRect { x: 0, y: 0, w: 64, h: 64, data: vec![0xFF, 0xD8, self.seq as u8, 0xFF, 0xD9] }],
                cursor: Some((10, 20)),
                cursor_in_frame: false,
            }))
        })
    }
    fn request_keyframe(&self) {
        self.want_key.store(true, Ordering::SeqCst);
        self.log.lock().unwrap().keyframe_requests += 1;
    }
    fn set_quality(&self, quality: Quality) {
        *self.quality.lock().unwrap() = quality;
        self.want_key.store(true, Ordering::SeqCst);
        self.log.lock().unwrap().qualities.push(quality);
    }
    fn select_display(&self, index: u32) -> Result<()> {
        if index >= 2 {
            return Err(SessionError::Media(format!("no display {index}")));
        }
        self.display.store(index, Ordering::SeqCst);
        self.want_key.store(true, Ordering::SeqCst);
        self.log.lock().unwrap().displays.push(index);
        Ok(())
    }
}

impl Drop for FakeStream {
    fn drop(&mut self) {
        if let Ok(mut log) = self.log.lock() {
            log.live_streams -= 1;
        }
    }
}

// ------------------------------------------------------------------ fake input / clipboard

#[derive(Default)]
pub struct RecordingInput {
    pub events: Mutex<Vec<(u32, InputEvent)>>,
    pub releases: AtomicU32,
    pub cancels: AtomicU32,
    /// Simulate a full injection queue (`try_inject` → `QueueFull`).
    pub full: AtomicBool,
}

impl RecordingInput {
    pub fn events(&self) -> Vec<(u32, InputEvent)> {
        self.events.lock().unwrap().clone()
    }
    pub fn releases(&self) -> u32 {
        self.releases.load(Ordering::SeqCst)
    }
    pub fn cancels(&self) -> u32 {
        self.cancels.load(Ordering::SeqCst)
    }
}

impl InputBackend for RecordingInput {
    fn inject(&self, display: u32, event: InputEvent) {
        self.events.lock().unwrap().push((display, event));
    }
    fn release_all(&self) {
        self.releases.fetch_add(1, Ordering::SeqCst);
    }
    fn try_inject(&self, display: u32, event: InputEvent) -> Result<(), InjectError> {
        if self.full.load(Ordering::SeqCst) {
            return Err(InjectError::QueueFull);
        }
        self.inject(display, event);
        Ok(())
    }
    fn cancel_pending(&self) {
        self.cancels.fetch_add(1, Ordering::SeqCst);
    }
}

/// In-memory clipboard: `copy` simulates the local user copying text.
pub struct MemClipboard {
    tx: broadcast::Sender<ClipboardData>,
    pub applied: Mutex<Vec<ClipboardData>>,
    /// Simulate the OS refusing the data (`set` → `Err`).
    pub refuse: AtomicBool,
}

impl MemClipboard {
    pub fn new() -> Self {
        Self { tx: broadcast::channel(16).0, applied: Mutex::default(), refuse: AtomicBool::new(false) }
    }
    pub fn copy(&self, text: &str) {
        let _ = self.tx.send(ClipboardData::Text(text.into()));
    }
    pub fn applied(&self) -> Vec<ClipboardData> {
        self.applied.lock().unwrap().clone()
    }
    pub fn subscribers(&self) -> usize {
        self.tx.receiver_count()
    }
}

impl ClipboardBackend for MemClipboard {
    fn subscribe(&self) -> broadcast::Receiver<ClipboardData> {
        self.tx.subscribe()
    }
    fn set(&self, data: ClipboardData) -> Result<(), SessionError> {
        if self.refuse.load(Ordering::SeqCst) {
            return Err(SessionError::Input("refused by the test".into()));
        }
        self.applied.lock().unwrap().push(data);
        Ok(())
    }
}

// ------------------------------------------------------------------ events

pub struct Events {
    rx: mpsc::UnboundedReceiver<ServiceEvent>,
    pending: VecDeque<ServiceEvent>,
    pub all: Vec<ServiceEvent>,
}

impl Events {
    pub fn new(rx: mpsc::UnboundedReceiver<ServiceEvent>) -> Self {
        Self { rx, pending: VecDeque::new(), all: Vec::new() }
    }

    /// First not-yet-consumed event (in order) for which `f` returns `Some`.
    pub async fn wait<T>(&mut self, what: &str, mut f: impl FnMut(&ServiceEvent) -> Option<T>) -> T {
        if let Some(pos) = self.pending.iter().position(|e| f(e).is_some()) {
            let ev = self.pending.remove(pos).unwrap();
            return f(&ev).unwrap();
        }
        let rx = &mut self.rx;
        let pending = &mut self.pending;
        let all = &mut self.all;
        let res = timeout(WAIT, async {
            loop {
                let ev = rx.recv().await.expect("event stream ended");
                all.push(ev.clone());
                if let Some(t) = f(&ev) {
                    return t;
                }
                pending.push_back(ev);
            }
        })
        .await;
        match res {
            Ok(t) => t,
            Err(_) => panic!("timed out waiting for {what}; events so far: {:#?}", self.all),
        }
    }

    /// `SessionUpdated` for session `id` in `state`.
    pub async fn state(&mut self, id: &str, state: SessionState) -> SessionSnapshot {
        let what = format!("session {id} -> {state:?}");
        self.wait(&what, |e| match e {
            ServiceEvent::SessionUpdated(s) if s.id == id && s.state == state => Some(s.clone()),
            _ => None,
        })
        .await
    }

    /// `SessionUpdated` for any session with `role` in `state`.
    pub async fn role_state(&mut self, role: Role, state: SessionState) -> SessionSnapshot {
        let what = format!("{role:?} session -> {state:?}");
        self.wait(&what, |e| match e {
            ServiceEvent::SessionUpdated(s) if s.role == role && s.state == state => Some(s.clone()),
            _ => None,
        })
        .await
    }

    pub async fn incoming(&mut self) -> (RequestId, PeerId, PeerInfo, Permissions) {
        self.wait("IncomingRequest", |e| match e {
            ServiceEvent::IncomingRequest { request_id, peer_id, peer, requested, .. } => {
                Some((request_id.clone(), *peer_id, peer.clone(), *requested))
            }
            _ => None,
        })
        .await
    }

    /// Collect everything that arrives within `d`.
    pub async fn settle(&mut self, d: Duration) {
        let deadline = tokio::time::Instant::now() + d;
        while let Ok(Some(ev)) = tokio::time::timeout_at(deadline, self.rx.recv()).await {
            self.all.push(ev.clone());
            self.pending.push_back(ev);
        }
    }

    pub fn any(&self, f: impl Fn(&ServiceEvent) -> bool) -> bool {
        self.all.iter().any(f)
    }
}

// ------------------------------------------------------------------ nodes

pub struct Node {
    pub service: Service,
    pub events: Events,
    pub id: PeerId,
    /// The node's identity public key (what peers see as `peer_key`).
    pub key: [u8; 32],
    pub screen: Arc<FakeScreen>,
    pub input: Arc<RecordingInput>,
    pub clip: Arc<MemClipboard>,
    /// `ServiceConfig::downloads` (a temporary folder, deleted with the node).
    pub downloads: tempfile::TempDir,
}

pub fn peer_info(name: &str) -> PeerInfo {
    PeerInfo { display_name: name.into(), os: "TestOS 1.0".into(), app_version: "0.1.0".into() }
}

pub async fn node(server: &TestServer, name: &str, policy: HostPolicy, tuning: Tuning) -> Node {
    let identity = Arc::new(Identity::generate().unwrap());
    let id = identity.peer_id();
    let key = identity.public_key();
    let screen = Arc::new(FakeScreen::new());
    let input = Arc::new(RecordingInput::default());
    let clip = Arc::new(MemClipboard::new());
    let backends = Backends { screen: screen.clone(), input: input.clone(), clipboard: clip.clone() };
    let downloads = tempfile::tempdir().unwrap();
    let cfg = ServiceConfig {
        server: server.addr(),
        identity,
        local: peer_info(name),
        host: policy,
        downloads: downloads.path().join("Downloads"),
    };
    let (service, rx) = Service::start_with(cfg, backends, tuning);
    let mut events = Events::new(rx);
    events
        .wait("online", |e| matches!(e, ServiceEvent::NetStatus(NetStatus::Online(_))).then_some(()))
        .await;
    assert_eq!(service.net_status(), NetStatus::Online(id));
    Node { service, events, id, key, screen, input, clip, downloads }
}

impl Node {
    /// Where this node saves received files (created on the first one).
    pub fn downloads_dir(&self) -> std::path::PathBuf {
        self.downloads.path().join("Downloads")
    }
}

pub fn password_policy(password: &str) -> HostPolicy {
    HostPolicy { password_hash: Some(hash_password(password).unwrap()), ..HostPolicy::default() }
}

/// Collects frames handed to a viewer sink.
pub fn frame_sink() -> (VideoSink, mpsc::UnboundedReceiver<VideoFrame>) {
    let (tx, rx) = mpsc::unbounded_channel();
    let sink: VideoSink = Arc::new(move |f: &VideoFrame| tx.send(f.clone()).is_ok());
    (sink, rx)
}

pub async fn next_frame(rx: &mut mpsc::UnboundedReceiver<VideoFrame>) -> VideoFrame {
    timeout(WAIT, rx.recv()).await.expect("no frame in time").expect("sink closed")
}

/// Poll `f` until it returns true (or panic after WAIT).
pub async fn eventually(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + WAIT;
    while !f() {
        if tokio::time::Instant::now() > deadline {
            panic!("timed out waiting for {what}");
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

// ------------------------------------------------------------------ raw kr-net peers

pub struct RawPeer {
    pub identity: Arc<Identity>,
    pub rdv: RendezvousHandle,
    pub events: mpsc::Receiver<RendezvousEvent>,
}

pub async fn raw_peer(server: &TestServer) -> RawPeer {
    let identity = Arc::new(Identity::generate().unwrap());
    let (rdv, events) = spawn_rendezvous_with(server.addr(), identity.clone(), fast_tuning().rendezvous);
    let mut watch = rdv.status_watch();
    timeout(WAIT, watch.wait_for(|s| matches!(s, NetStatus::Online(_)))).await.unwrap().unwrap();
    RawPeer { identity, rdv, events }
}

/// Next message that is not a Ping (Pings are answered).
pub async fn recv(ch: &mut SecureChannel) -> SessionMsg {
    loop {
        let msg = timeout(WAIT, ch.recv()).await.expect("message in time").expect("recv ok").expect("open");
        match msg {
            SessionMsg::Ping { nonce, sent_ms } => ch.send(&SessionMsg::Pong { nonce, sent_ms }).await.unwrap(),
            other => return other,
        }
    }
}

/// Everything (except Pings, which are answered) that arrives within `d`.
pub async fn collect(ch: &mut SecureChannel, d: Duration) -> Vec<SessionMsg> {
    let deadline = tokio::time::Instant::now() + d;
    let mut out = Vec::new();
    while let Ok(res) = tokio::time::timeout_at(deadline, ch.recv()).await {
        match res.expect("recv ok").expect("open") {
            SessionMsg::Ping { nonce, sent_ms } => ch.send(&SessionMsg::Pong { nonce, sent_ms }).await.unwrap(),
            other => out.push(other),
        }
    }
    out
}
