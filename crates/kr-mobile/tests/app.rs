//! The mobile core against a real server and a real host session: the host
//! captures a synthetic screen and records the input it gets.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::future::BoxFuture;
use kr_mobile::app::{App, Config};
use kr_mobile::touch::Phase;
use kr_server::{RateLimit, Server, ServerConfig};
use kr_session::*;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};

const WAIT: Duration = Duration::from_secs(15);

// ------------------------------------------------------------------ host side

struct Picture;

impl ScreenBackend for Picture {
    fn displays(&self) -> Result<Vec<DisplayInfo>> {
        let display = |index, name: &str| DisplayInfo {
            index,
            name: name.into(),
            width: 640,
            height: 400,
            scale_milli: 1000,
            primary: index == 0,
        };
        Ok(vec![display(0, "Main"), display(1, "Side")])
    }
    fn start(&self, display: u32, _: Quality) -> Result<Box<dyn FrameStream>> {
        Ok(Box::new(Stream { display: Mutex::new(display), seq: 0 }))
    }
}

struct Stream {
    display: Mutex<u32>,
    seq: u64,
}

impl FrameStream for Stream {
    fn next_frame(&mut self) -> BoxFuture<'_, Result<Option<VideoFrame>>> {
        Box::pin(async move {
            tokio::time::sleep(Duration::from_millis(15)).await;
            self.seq += 1;
            let display = *self.display.lock().unwrap();
            let rgb = if display == 0 { [200u8, 40, 20] } else { [20, 60, 200] };
            let pixels: Vec<u8> = rgb.iter().copied().cycle().take(640 * 400 * 3).collect();
            let mut data = Vec::new();
            jpeg_encoder::Encoder::new(&mut data, 95).encode(&pixels, 640, 400, jpeg_encoder::ColorType::Rgb).unwrap();
            Ok(Some(VideoFrame {
                seq: self.seq,
                display,
                width: 640,
                height: 400,
                codec: VideoCodec::Jpeg,
                keyframe: true,
                captured_ms: 0,
                rects: vec![FrameRect { x: 0, y: 0, w: 640, h: 400, data }],
                cursor: Some((10, 20)),
                cursor_in_frame: false,
            }))
        })
    }
    fn request_keyframe(&self) {}
    fn set_quality(&self, _: Quality) {}
    fn select_display(&self, index: u32) -> Result<()> {
        *self.display.lock().unwrap() = index;
        Ok(())
    }
}

#[derive(Default)]
struct Recorder(Mutex<Vec<InputEvent>>);

impl InputBackend for Recorder {
    fn inject(&self, _: u32, event: InputEvent) {
        self.0.lock().unwrap().push(event);
    }
    fn release_all(&self) {}
}

struct Board {
    tx: broadcast::Sender<ClipboardData>,
    set: Mutex<Vec<ClipboardData>>,
}

impl ClipboardBackend for Board {
    fn subscribe(&self) -> broadcast::Receiver<ClipboardData> {
        self.tx.subscribe()
    }
    fn set(&self, data: ClipboardData) -> Result<()> {
        self.set.lock().unwrap().push(data);
        Ok(())
    }
}

struct Host {
    service: Service,
    events: mpsc::UnboundedReceiver<ServiceEvent>,
    input: Arc<Recorder>,
    board: Arc<Board>,
    downloads: std::path::PathBuf,
}

async fn host(server: &str, key: &Path, password: Option<&str>) -> Host {
    let input = Arc::new(Recorder::default());
    let board = Arc::new(Board { tx: broadcast::channel(8).0, set: Mutex::default() });
    let downloads = key.with_extension("downloads");
    let cfg = ServiceConfig {
        server: server.into(),
        identity: Arc::new(Identity::load_or_create(key).unwrap()),
        local: PeerInfo { display_name: "Office PC".into(), os: "Windows 11".into(), app_version: "0".into() },
        host: HostPolicy { password_hash: password.map(|p| hash_password(p).unwrap()), ..HostPolicy::default() },
        downloads: downloads.clone(),
    };
    let backends = Backends { screen: Arc::new(Picture), input: input.clone(), clipboard: board.clone() };
    let (service, events) = Service::start(cfg, backends);
    let deadline = Instant::now() + WAIT;
    while !matches!(service.net_status(), NetStatus::Online(_)) {
        assert!(Instant::now() < deadline, "the host never registered");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    Host { service, events, input, board, downloads }
}

impl Host {
    fn address(&self) -> String {
        self.service.local_id().to_string()
    }

    /// Answer the next request on the host's screen.
    async fn accept(&mut self) {
        loop {
            let event = tokio::time::timeout(WAIT, self.events.recv()).await.expect("no request").unwrap();
            if let ServiceEvent::IncomingRequest { request_id, .. } = event {
                return self.service.respond_incoming(&request_id, true, None).unwrap();
            }
        }
    }
}

async fn server() -> String {
    let cfg = ServerConfig {
        rendezvous_addr: "127.0.0.1:0".parse().unwrap(),
        relay_addr: "127.0.0.1:0".parse().unwrap(),
        conn_rate: RateLimit::UNLIMITED,
        connect_rate: RateLimit::UNLIMITED,
        ..ServerConfig::default()
    };
    let server = Server::bind(cfg).await.unwrap();
    let addr = server.rendezvous_addr().to_string();
    tokio::spawn(server.run());
    addr
}

// ------------------------------------------------------------------ phone side

struct Phone(Option<App>);

impl Phone {
    /// `App` owns a runtime, which must not be created or dropped on an async thread.
    fn start(dir: &Path, server: &str) -> Self {
        let config = Config {
            data_dir: dir.join("data"),
            received_dir: dir.join("received"),
            device_name: "iPhone".into(),
            os: "iOS 18.2".into(),
            version: "0.1.8".into(),
            server: Some(server.into()),
        };
        Self(Some(std::thread::spawn(move || App::start(config).unwrap()).join().unwrap()))
    }
    fn app(&self) -> &App {
        self.0.as_ref().unwrap()
    }
    fn call(&self, name: &str, args: Value) -> Value {
        serde_json::from_str(&self.app().call(name, &args.to_string())).unwrap()
    }
    fn state(&self) -> Value {
        serde_json::from_str(&self.app().next_state(0, WAIT).unwrap()).unwrap()
    }
    async fn until(&self, what: &str, test: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + WAIT;
        loop {
            let state = self.state();
            if test(&state) {
                return state;
            }
            assert!(Instant::now() < deadline, "never {what}: {state:#}");
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    }
    async fn session(&self, state: &str) -> Value {
        let found = self.until(state, |s| s["session"]["state"] == state).await;
        found["session"].clone()
    }
}

impl Drop for Phone {
    fn drop(&mut self) {
        let app = self.0.take();
        let _ = std::thread::spawn(move || drop(app)).join();
    }
}

async fn eventually(what: &str, test: impl Fn() -> bool) {
    let deadline = Instant::now() + WAIT;
    while !test() {
        assert!(Instant::now() < deadline, "never {what}");
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}

// ------------------------------------------------------------------ tests

#[tokio::test(flavor = "multi_thread")]
async fn connects_shows_the_screen_and_controls_it() {
    let dir = tempfile::tempdir().unwrap();
    let server = server().await;
    let mut host = host(&server, &dir.path().join("host.key"), None).await;
    let phone = Phone::start(dir.path(), &server);
    phone.until("online", |s| s["network"] == "online").await;

    assert_eq!(phone.call("connect", json!({ "address": host.address() })), json!({ "ok": true }));
    phone.session("awaiting_accept").await;
    host.accept().await;
    let session = phone.session("connected").await;
    assert_eq!((&session["name"], &session["os"]), (&json!("Office PC"), &json!("Windows 11")));
    assert_eq!((&session["canControl"], &session["canFiles"]), (&json!(true), &json!(true)));

    // The picture arrives, tile by tile.
    let app = phone.app();
    eventually("drew a frame", || app.frame((320.0, 400.0), 0.0).is_some_and(|(_, i, _)| i.width == 640)).await;
    let (_, screen) = app.screen().unwrap();
    let mut tile = vec![0; 512 * 512 * 4];
    assert!(screen.read_tile(0, 0, &mut tile) > 0);
    assert!(tile[0] > 180 && tile[1] < 70 && tile[3] == 255, "{:?}", &tile[..4]);
    let info = screen.info();
    assert_eq!((info.cursor_x, info.cursor_y), (10, 20));

    // Another display.
    let session = phone.until("displays", |s| s["session"]["displays"].as_array().is_some_and(|d| d.len() == 2)).await;
    assert_eq!(session["session"]["displays"][0]["primary"], true);
    phone.call("selectDisplay", json!({ "index": 1 }));
    phone.until("the second display", |s| s["session"]["activeDisplay"] == 1).await;
    eventually("showed the second display", || {
        let mut tile = vec![0; 512 * 512 * 4];
        screen.read_tile(0, 0, &mut tile) > 0 && tile[2] > 180
    })
    .await;

    // A tap and keys reach the host: 640x400 in a 320x400 view is 320x200 at y 100.
    app.frame((320.0, 400.0), 0.0);
    app.touch(false, Phase::Down, 1, 80.0, 200.0, 10.0);
    app.touch(false, Phase::Up, 1, 80.0, 200.0, 60.0);
    phone.call("pressKeys", json!({ "keys": "ControlLeft+KeyC" }));
    eventually("got the input", || host.input.0.lock().unwrap().len() >= 7).await;
    let got = host.input.0.lock().unwrap().clone();
    assert_eq!(got[0], InputEvent::MouseMove { x: 0.25, y: 0.5 });
    assert_eq!(got[3], InputEvent::Key { code: "ControlLeft".into(), down: true });
    assert_eq!(got[6], InputEvent::Key { code: "ControlLeft".into(), down: false });

    // The computer is remembered, and gone from the list when removed.
    let state = phone.state();
    assert_eq!(state["devices"][0]["name"], "Office PC");
    assert_eq!(state["devices"][0]["saved"], false);
    phone.call("saveDevice", json!({ "address": host.address(), "name": "Shop", "favorite": true }));
    assert_eq!(phone.state()["devices"][0]["name"], "Shop");

    assert_eq!(phone.call("disconnect", json!({})), json!({ "ok": true }));
    assert!(phone.state()["session"].is_null());
    phone.call("removeDevice", json!({ "address": host.address() }));
    assert_eq!(phone.state()["devices"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn chat_clipboard_and_files() {
    let dir = tempfile::tempdir().unwrap();
    let server = server().await;
    let mut host = host(&server, &dir.path().join("host.key"), None).await;
    let phone = Phone::start(dir.path(), &server);
    phone.until("online", |s| s["network"] == "online").await;
    phone.call("connect", json!({ "address": host.address() }));
    phone.session("awaiting_accept").await;
    host.accept().await;
    let id = phone.session("connected").await["id"].as_str().unwrap().to_string();
    assert!(!id.is_empty());

    phone.call("sendChat", json!({ "text": "  សួស្តី " }));
    let host_id = host.service.sessions()[0].id.clone();
    host.service.send_chat(&host_id, "hello".into()).unwrap();
    let state =
        phone.until("two messages", |s| s["session"]["messages"].as_array().is_some_and(|m| m.len() == 2)).await;
    let from_me: Vec<_> =
        state["session"]["messages"].as_array().unwrap().iter().map(|m| m["fromMe"] == true).collect();
    assert_eq!(from_me.iter().filter(|m| **m).count(), 1);
    assert_eq!(state["session"]["unread"], 1);
    phone.call("readChat", json!({}));
    assert_eq!(phone.state()["session"]["unread"], 0);

    // Clipboard: out only on request, in without asking.
    assert_eq!(phone.call("sendClipboard", json!({ "text": "" })), json!({ "error": "clipboard_empty" }));
    phone.call("sendClipboard", json!({ "text": "from the phone" }));
    eventually("got the clipboard", || {
        host.board.set.lock().unwrap().contains(&ClipboardData::Text("from the phone".into()))
    })
    .await;
    host.board.tx.send(ClipboardData::Text("from the computer".into())).unwrap();
    let copied = Mutex::new(None);
    eventually("copied", || {
        let mut copied = copied.lock().unwrap();
        *copied = copied.take().or_else(|| phone.app().take_clipboard());
        copied.is_some()
    })
    .await;
    assert_eq!(copied.into_inner().unwrap().as_deref(), Some("from the computer"));
    assert_eq!(phone.app().take_clipboard(), None);

    // Files, both ways.
    let photo = dir.path().join("photo.jpg");
    std::fs::write(&photo, vec![7u8; 300_000]).unwrap();
    assert_eq!(phone.call("sendFiles", json!({ "paths": [photo] })), json!({ "ok": 1 }));
    phone.until("sent", |s| s["session"]["transfers"][0]["state"] == "done").await;
    assert_eq!(std::fs::read(host.downloads.join("photo.jpg")).unwrap().len(), 300_000);
    let report = dir.path().join("report.pdf");
    std::fs::write(&report, b"pdf").unwrap();
    host.service.send_files(&host_id, vec![report]).unwrap();
    let state = phone
        .until("received", |s| {
            s["session"]["transfers"][0]["name"] == "report.pdf" && s["session"]["transfers"][0]["state"] == "done"
        })
        .await;
    let file = phone.call("receivedFile", json!({ "id": state["session"]["transfers"][0]["id"] }));
    assert_eq!(std::fs::read(file["ok"].as_str().unwrap()).unwrap(), b"pdf");
}

/// Phones cut the network of an app that is not on screen, even while it shows
/// the file picker. Back in the app, the session returns by itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_session_lost_while_away_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let server = server().await;
    let key = dir.path().join("host.key");
    // The computer has its own runtime: dropping that cuts the connection
    // without a goodbye.
    let start = || {
        let runtime = std::thread::spawn(|| tokio::runtime::Runtime::new().unwrap()).join().unwrap();
        let (server, key) = (server.clone(), key.clone());
        let host = runtime.spawn(async move { host(&server, &key, Some("correct horse")).await });
        (runtime, host)
    };
    let (runtime, computer) = start();
    let computer = computer.await.unwrap();
    let phone = Phone::start(dir.path(), &server);
    phone.until("online", |s| s["network"] == "online").await;
    phone.call("connect", json!({ "address": computer.address(), "password": "wrong" }));
    phone.until("a refusal", |s| s["session"]["reason"] == "wrong_password").await;
    phone.call("submitPassword", json!({ "password": "correct horse" }));
    let before = phone.session("connected").await;

    let id = computer.service.sessions()[0].id.clone();
    computer.service.send_chat(&id, "hello".into()).unwrap();
    let report = dir.path().join("report.pdf");
    std::fs::write(&report, b"pdf").unwrap();
    computer.service.send_files(&id, vec![report]).unwrap();
    let received = |s: &Value| s["session"]["transfers"][0]["state"] == "done" && s["session"]["unread"] == 1;
    let old = phone.until("received", received).await["session"]["transfers"][0]["id"].clone();

    runtime.shutdown_background();
    drop(computer);
    let lost = phone.session("failed").await;
    assert!(["network_error", "connection_lost"].contains(&lost["reason"].as_str().unwrap()), "{}", lost["reason"]);
    // Picked while the network was gone.
    let photo = dir.path().join("photo.jpg");
    std::fs::write(&photo, vec![7u8; 300_000]).unwrap();
    assert_eq!(phone.call("sendFiles", json!({ "paths": [photo] })), json!({ "ok": 1 }));

    let (runtime, computer) = start();
    let computer = computer.await.unwrap();
    phone.call("resume", json!({}));
    assert_eq!(phone.state()["session"]["name"], "Office PC", "still named while connecting");
    let after = phone.session("connected").await;
    assert_ne!(after["id"], before["id"]);
    assert_eq!(after["messages"][0]["text"], "hello");
    let state = phone
        .until("sent", |s| {
            let t = &s["session"]["transfers"];
            t.as_array().is_some_and(|t| t.len() == 2) && t[0]["state"] == "done"
        })
        .await;
    assert_eq!(state["session"]["transfers"][0]["name"], "photo.jpg");
    assert_ne!(state["session"]["transfers"][0]["id"], old);
    assert_eq!(std::fs::read(computer.downloads.join("photo.jpg")).unwrap().len(), 300_000);
    let file = phone.call("receivedFile", json!({ "id": old }));
    assert_eq!(std::fs::read(file["ok"].as_str().unwrap()).unwrap(), b"pdf");

    // Ended on purpose: it stays ended.
    let id = computer.service.sessions()[0].id.clone();
    computer.service.disconnect(&id).unwrap();
    phone.session("closed").await;
    phone.call("resume", json!({}));
    phone.until("online again", |s| s["network"] == "online").await;
    assert_eq!(phone.state()["session"]["state"], "closed");
    runtime.shutdown_background();
}

#[tokio::test(flavor = "multi_thread")]
async fn passwords_and_a_changed_key() {
    let dir = tempfile::tempdir().unwrap();
    let server = server().await;
    let host = host(&server, &dir.path().join("host.key"), Some("correct horse")).await;
    let phone = Phone::start(dir.path(), &server);
    phone.until("online", |s| s["network"] == "online").await;

    phone.call("connect", json!({ "address": host.address(), "password": "wrong" }));
    let state = phone.until("a refusal", |s| s["session"]["reason"] == "wrong_password").await;
    assert_eq!((&state["session"]["state"], &state["session"]["attemptsLeft"]), (&json!("authenticating"), &json!(2)));
    phone.call("submitPassword", json!({ "password": "correct horse" }));
    let session = phone.session("connected").await;
    assert!(!session["fingerprint"].as_str().unwrap().is_empty());

    // The key was pinned: another key for this address is refused until trusted.
    phone.call("disconnect", json!({}));
    let pins = dir.path().join("data/known_keys.json");
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&pins).unwrap()).unwrap();
    assert!(saved[host.address()]["key"].is_string());
    saved[host.address()]["key"] = json!("11".repeat(32));
    drop(phone);
    std::fs::write(&pins, saved.to_string()).unwrap();
    let phone = Phone::start(dir.path(), &server);
    phone.until("online", |s| s["network"] == "online").await;
    phone.call("connect", json!({ "address": host.address(), "password": "correct horse" }));
    assert_eq!(phone.session("failed").await["reason"], "identity_changed");
    phone.call("trustNewKey", json!({}));
    phone.session("awaiting_accept").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn settings_last_and_bad_input_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let phone = Phone::start(dir.path(), "127.0.0.1:1");
    let state = phone.state();
    assert_eq!((&state["language"], &state["deviceName"]), (&json!("km"), &json!("iPhone")));
    assert_eq!((&state["session"], &state["trackpad"]), (&Value::Null, &json!(false)));

    assert_eq!(phone.call("connect", json!({ "address": "12 34" })), json!({ "error": "invalid_address" }));
    assert_eq!(phone.call("connect", json!({ "address": "482113907" })), json!({ "error": "offline" }));
    assert_eq!(phone.call("setLanguage", json!({ "language": "xx" })), json!({ "error": "invalid_value" }));
    assert_eq!(phone.call("setServer", json!({ "server": "not a host" })), json!({ "error": "invalid_server" }));
    assert_eq!(phone.call("nonsense", json!({})), json!({ "error": "unknown_command" }));
    assert_eq!(phone.call("sendChat", json!({ "text": "hi" })), json!({ "error": "no_session" }));

    phone.call("setLanguage", json!({ "language": "en" }));
    phone.call("setTrackpad", json!({ "on": true }));
    phone.call("setDeviceName", json!({ "name": " Sok's phone " }));
    let seen = phone.state()["revision"].as_u64().unwrap();
    assert!(phone.app().next_state(seen + 1000, Duration::from_millis(30)).is_none(), "waits, then gives up");
    drop(phone);

    let state = Phone::start(dir.path(), "127.0.0.1:1").state();
    assert_eq!((&state["language"], &state["trackpad"]), (&json!("en"), &json!(true)));
    assert_eq!(state["deviceName"], "Sok's phone");
}
