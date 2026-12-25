//! The running app: one [`Service`], at most one session, and what the device
//! remembers. The native side sends commands by name ([`App::call`]), reads the
//! state document ([`App::next_state`]) and draws the [`Screen`].
//!
//! Viewer only. Incoming sessions are refused: neither iOS nor Android lets an
//! app inject input into other apps, so a phone can't be controlled.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

use kr_profile::address::{DEFAULT_SERVER, clean_name, normalize_server};
use kr_profile::known_keys::{self, KnownKeys, PinOutcome};
use kr_profile::peers::{Contact, RecentSession, parse_peer_id};
use kr_profile::store::{JsonStore, lock, now_ms};
use kr_profile::{contacts, recent};
use kr_proto::PeerId;
use kr_session::{
    Backends, ClipboardBackend, ClipboardData, ConnectOptions, HostPolicy, Identity, InputEvent, NetStatus, PeerInfo,
    Quality, Service, ServiceConfig, ServiceEvent, SessionError, SessionSnapshot, SessionState,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};

use crate::keys;
use crate::state::{Display, Message, RemoteState, Session, Settings, Transfer, devices};
use crate::touch::{Layout, Phase, Viewport};
use crate::video::{Screen, ScreenInfo, screen};

/// Chat messages kept per session.
const MAX_MESSAGES: usize = 200;
/// Ended transfers kept per session, as many as the service remembers.
const MAX_ENDED_TRANSFERS: usize = 100;
/// Largest clipboard text accepted either way, as on the desktop.
const MAX_CLIPBOARD: usize = 1024 * 1024;

/// What the native side knows and the core doesn't.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    /// App-private folder for the identity key and the JSON files.
    pub data_dir: PathBuf,
    /// Where received files land before the user saves or shares them.
    pub received_dir: PathBuf,
    /// Name the system gives this device, e.g. "iPhone".
    pub device_name: String,
    /// Shown to the other side, e.g. "iOS 18.2".
    pub os: String,
    pub version: String,
    /// Development and tests only: use this server and don't save it.
    #[serde(default)]
    pub server: Option<String>,
}

/// Why a command was refused: a code the app translates.
pub type Refusal = &'static str;

/// Peer clipboard text waits here until the native side copies it. The local
/// clipboard is only read when the user asks: both systems announce every read.
#[derive(Default)]
struct Clipboard {
    incoming: Mutex<Option<String>>,
    changes: OnceLock<broadcast::Sender<ClipboardData>>,
}

impl ClipboardBackend for Clipboard {
    fn subscribe(&self) -> broadcast::Receiver<ClipboardData> {
        self.changes.get_or_init(|| broadcast::channel(1).0).subscribe()
    }
    fn set(&self, data: ClipboardData) -> kr_session::Result<()> {
        match data {
            ClipboardData::Text(text) if text.len() <= MAX_CLIPBOARD => {
                *lock(&self.incoming) = Some(text);
                Ok(())
            }
            _ => Err(SessionError::Input("clipboard data refused".into())),
        }
    }
}

/// A connection that dropped while the app was away is restored when the
/// person is back this soon. Later, they are asked first.
const RESTORE_WITHIN_MS: u64 = 5 * 60_000;
/// A drop this soon after coming back happened while the app was away: a
/// suspended app only finds out when it runs again.
const NOTICED_LATE_MS: u64 = 10_000;
/// Give up restoring when the server can't be reached for this long.
const RESTORE_TIMEOUT: Duration = Duration::from_secs(20);

/// The session on screen.
///
/// Phones cut the network of an app that is not on screen after a few seconds
/// (Android 15, iOS), even while it shows the system's file picker. So a lost
/// session is continued by a new one, which takes over what the person sees.
struct Current {
    peer: PeerId,
    view: Session,
    screen: Arc<Screen>,
    connected: bool,
    next_message: u32,
    /// What the person typed, to connect again. Never written to disk.
    password: Option<String>,
    /// It was connected at some point, or continues a session that was.
    known: bool,
    lost_ms: u64,
    /// Set while waiting for the server to connect again.
    restore_until: Option<Instant>,
    /// Files picked while there was no connection.
    outbox: Vec<PathBuf>,
    /// Files received before the connection was lost.
    kept: HashMap<u32, PathBuf>,
    /// Transfers are numbered from here, after those of the lost session.
    first_transfer: u32,
}

impl Current {
    fn new(peer: PeerId, snap: &SessionSnapshot, screen: Arc<Screen>, password: Option<String>) -> Self {
        let mut view = Session::new(peer, snap.id.clone());
        view.apply(snap);
        Self {
            peer,
            view,
            screen,
            connected: false,
            next_message: 1,
            password,
            known: false,
            lost_ms: 0,
            restore_until: None,
            outbox: Vec::new(),
            kept: HashMap::new(),
            first_transfer: 0,
        }
    }

    /// The network failed a session that was connected.
    fn lost(&self) -> bool {
        self.known
            && self.view.state == "failed"
            && ["network_error", "connection_lost", "timed_out"].contains(&self.view.reason.as_str())
    }

    fn restore(&mut self) {
        self.restore_until = Some(Instant::now() + RESTORE_TIMEOUT);
        self.view.state = "connecting";
        self.view.reason.clear();
    }

    /// Where the received file `transfer` is.
    fn received(&self, service: &Service, transfer: u32) -> Option<PathBuf> {
        let current = || service.received_file(&self.view.id, transfer.checked_sub(self.first_transfer)?);
        self.kept.get(&transfer).cloned().or_else(current)
    }

    /// Take over the chat, the files and the names of `old`, which has ended.
    fn continue_from(&mut self, mut old: Current, service: &Service) {
        for t in &mut old.view.transfers {
            if t.state == "waiting" || t.state == "active" {
                t.state = "failed";
            }
        }
        let received = old.view.transfers.iter().filter(|t| !t.sending && t.state == "done");
        self.kept = received.filter_map(|t| Some((t.id, old.received(service, t.id)?))).collect();
        self.first_transfer = old.view.transfers.iter().map(|t| t.id).max().unwrap_or(old.first_transfer);
        self.view.transfers = old.view.transfers;
        self.view.messages = old.view.messages;
        self.view.unread = old.view.unread;
        self.view.name = old.view.name;
        self.view.os = old.view.os;
        self.next_message = old.next_message;
        self.known = old.known;
        self.outbox = old.outbox;
    }

    fn update(&mut self, mut transfer: Transfer) {
        transfer.id += self.first_transfer;
        let list = &mut self.view.transfers;
        match list.iter_mut().find(|t| t.id == transfer.id) {
            Some(known) => *known = transfer,
            None => list.insert(0, transfer),
        }
        // The service forgets old files too.
        let ended = |t: &Transfer| t.state != "waiting" && t.state != "active";
        if list.iter().filter(|t| ended(t)).count() > MAX_ENDED_TRANSFERS {
            list.iter().rposition(ended).map(|oldest| list.remove(oldest));
        }
    }
}

#[derive(Default)]
struct Model {
    revision: u64,
    network: &'static str,
    session: Option<Current>,
    /// When the app last came to the front.
    resumed_ms: u64,
    /// Numbers the screens, so a view never mixes the tiles of two sessions.
    epoch: u32,
}

struct Shared {
    config: Config,
    fingerprint: String,
    model: Mutex<Model>,
    changed: Condvar,
    settings: JsonStore<Settings>,
    contacts: JsonStore<Vec<Contact>>,
    recent: JsonStore<Vec<RecentSession>>,
    known_keys: JsonStore<KnownKeys>,
    clipboard: Arc<Clipboard>,
    /// The view on screen: size, zoom and fingers, and the session it last drew.
    viewport: Mutex<(u32, Viewport)>,
}

pub struct App {
    shared: Arc<Shared>,
    service: Service,
    // Dropped last: the service's tasks run on it.
    _runtime: tokio::runtime::Runtime,
}

impl App {
    pub fn start(config: Config) -> Result<Self, String> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("kr-net")
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let dir = config.data_dir.clone();
        let identity = Arc::new(Identity::load_or_create(&dir.join("identity.key")).map_err(|e| e.to_string())?);
        let clipboard = Arc::new(Clipboard::default());
        let shared = Arc::new(Shared {
            fingerprint: identity.fingerprint(),
            model: Mutex::new(Model { revision: 1, network: "connecting", ..Model::default() }),
            changed: Condvar::new(),
            settings: JsonStore::open(dir.join("settings.json"), Settings::default),
            contacts: JsonStore::open(dir.join("contacts.json"), Vec::new),
            recent: JsonStore::open(dir.join("recent.json"), Vec::new),
            known_keys: JsonStore::open(dir.join("known_keys.json"), KnownKeys::new),
            clipboard: clipboard.clone(),
            viewport: Mutex::default(),
            config,
        });
        let cfg = ServiceConfig {
            server: shared.server(),
            identity,
            local: shared.peer_info(),
            host: HostPolicy { accept_incoming: false, ..HostPolicy::default() },
            downloads: shared.config.received_dir.clone(),
        };
        let backends = Backends { clipboard, ..Backends::none() };
        let guard = runtime.enter();
        let (service, events) = Service::start(cfg, backends);
        tokio::spawn(pump(shared.clone(), service.clone(), events));
        drop(guard);
        Ok(Self { shared, service, _runtime: runtime })
    }

    // ------------------------------------------------------------------ state

    /// The state document once its revision is newer than `seen`; `None` after `timeout`.
    pub fn next_state(&self, seen: u64, timeout: Duration) -> Option<String> {
        let deadline = Instant::now() + timeout;
        let mut model = lock(&self.shared.model);
        while model.revision <= seen {
            let left = deadline.checked_duration_since(Instant::now())?;
            model = self.shared.changed.wait_timeout(model, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        serde_json::to_string(&self.shared.document(&model)).ok()
    }

    /// Text the other side copied, once.
    pub fn take_clipboard(&self) -> Option<String> {
        lock(&self.shared.clipboard.incoming).take()
    }

    // ------------------------------------------------------------------ screen

    /// The current screen and its number, which changes with every session.
    pub fn screen(&self) -> Option<(u32, Arc<Screen>)> {
        let model = lock(&self.shared.model);
        model.session.as_ref().map(|s| (model.epoch, s.screen.clone()))
    }

    /// Once per display refresh: how to draw the current session in a view of
    /// `size` points. `None` without a session.
    pub fn frame(&self, size: (f32, f32), now: f64) -> Option<(u32, ScreenInfo, Layout)> {
        let (epoch, screen) = self.screen()?;
        let control = self.can_control();
        let info = screen.info();
        let cursor = (info.cursor_x >= 0).then_some((info.cursor_x, info.cursor_y));
        let mut guard = lock(&self.shared.viewport);
        let (drawn, viewport) = &mut *guard;
        if *drawn != epoch {
            *drawn = epoch;
            viewport.reset();
        }
        viewport.trackpad = self.shared.settings.read(|s| s.trackpad);
        viewport.control = control;
        viewport.set_view(size.0, size.1);
        viewport.set_remote(info.width, info.height);
        let glide = viewport.coast(now);
        let layout = viewport.frame(cursor, now);
        drop(guard);
        if !glide.is_empty() {
            self.input(glide);
        }
        Some((epoch, info, layout))
    }

    /// A finger on the picture, or on the pad below it.
    pub fn touch(&self, on_pad: bool, phase: Phase, id: i64, x: f32, y: f32, now: f64) {
        let events = {
            let viewport = &mut lock(&self.shared.viewport).1;
            if on_pad { viewport.pad(phase, id, x, y, now) } else { viewport.touch(phase, id, x, y, now) }
        };
        self.input(events);
    }

    /// Show the whole remote screen again.
    pub fn show_all(&self) {
        lock(&self.shared.viewport).1.show_all();
    }

    fn can_control(&self) -> bool {
        lock(&self.shared.model).session.as_ref().is_some_and(|s| s.connected && s.view.can_control)
    }

    // ------------------------------------------------------------------ input

    /// Send `events` to the computer. Ignored unless it allows control.
    pub fn input(&self, events: Vec<InputEvent>) {
        let id = {
            let model = lock(&self.shared.model);
            model.session.as_ref().filter(|s| s.connected && s.view.can_control).map(|s| s.view.id.clone())
        };
        if let (Some(id), false) = (id, events.is_empty()) {
            let _ = self.service.send_input(&id, events);
        }
    }

    // ------------------------------------------------------------------ commands

    /// Run the command `name` with its JSON arguments. The reply is
    /// `{"ok": value}` or `{"error": "code"}`.
    pub fn call(&self, name: &str, args: &str) -> String {
        let args: Value = serde_json::from_str(args).unwrap_or(Value::Null);
        let reply = match self.command(name, &args) {
            Ok(value) => json!({ "ok": value }),
            Err(code) => json!({ "error": code }),
        };
        reply.to_string()
    }

    fn command(&self, name: &str, args: &Value) -> Result<Value, Refusal> {
        let text = |key: &str| args[key].as_str().unwrap_or_default().to_string();
        let flag = |key: &str| args[key].as_bool().unwrap_or_default();
        match name {
            "connect" => {
                let peer = parse_peer_id(&text("address")).map_err(|_| "invalid_address")?;
                self.shared.close_session(&self.service);
                self.shared.connect(&self.service, peer, Some(text("password")).filter(|p| !p.is_empty()))
            }
            "reconnect" => self.shared.connect_again(&self.service),
            // After the user confirmed that the computer's key may change.
            "trustNewKey" => {
                let peer = lock(&self.shared.model).session.as_ref().map(|s| s.peer).ok_or("no_session")?;
                self.shared.known_keys.modify(|keys| known_keys::forget(keys, peer)).map_err(|_| "not_saved")?;
                self.shared.close_session(&self.service);
                self.shared.connect(&self.service, peer, None)
            }
            "submitPassword" => {
                if let Some(s) = &mut lock(&self.shared.model).session {
                    s.password = Some(text("password"));
                }
                self.with_session(|id| self.service.submit_password(id, text("password")))
            }
            "disconnect" => {
                self.shared.close_session(&self.service);
                Ok(Value::Bool(true))
            }
            "sendChat" => {
                let message = text("text").trim().to_string();
                if message.is_empty() {
                    return Ok(Value::Bool(false));
                }
                self.with_session(|id| self.service.send_chat(id, message))
            }
            "readChat" => {
                self.shared.change(|m| {
                    if let Some(s) = &mut m.session {
                        s.view.unread = 0
                    }
                });
                Ok(Value::Bool(true))
            }
            "selectDisplay" => {
                let index = args["index"].as_u64().unwrap_or_default() as u32;
                self.with_session(|id| self.service.select_display(id, index))
            }
            "pressKeys" => {
                self.input(keys::chord(&text("keys")));
                Ok(Value::Bool(true))
            }
            "sendClipboard" => {
                let copied = text("text");
                if copied.is_empty() {
                    return Err("clipboard_empty");
                }
                if copied.len() > MAX_CLIPBOARD {
                    return Err("clipboard_too_large");
                }
                self.with_session(|id| self.service.send_clipboard_text(id, copied))
            }
            "sendFiles" => {
                let paths: Vec<PathBuf> = args["paths"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|p| p.as_str().map(PathBuf::from))
                    .collect();
                let count = paths.len();
                if count == 0 {
                    return Ok(json!(0));
                }
                // The connection dropped while the person was picking: send
                // them once it is back.
                if let Some(s) = lock(&self.shared.model).session.as_mut().filter(|s| s.known && !s.connected) {
                    s.outbox.extend(paths);
                    return Ok(json!(count));
                }
                self.with_session(|id| self.service.send_files(id, paths).map(|_| ()))?;
                Ok(json!(count))
            }
            "cancelTransfer" => {
                let transfer = args["id"].as_u64().unwrap_or_default() as u32;
                let first = lock(&self.shared.model).session.as_ref().map_or(0, |s| s.first_transfer);
                let transfer = transfer.checked_sub(first).ok_or("not_now")?;
                self.with_session(|id| self.service.cancel_transfer(id, transfer))
            }
            "receivedFile" => {
                let transfer = args["id"].as_u64().unwrap_or_default() as u32;
                let model = lock(&self.shared.model);
                let session = model.session.as_ref().ok_or("no_session")?;
                let path = session.received(&self.service, transfer).filter(|p| p.is_file()).ok_or("no_file")?;
                Ok(json!(path))
            }
            "saveDevice" => {
                let contact = Contact {
                    peer_id: text("address"),
                    alias: text("name"),
                    tags: Vec::new(),
                    favorite: flag("favorite"),
                    last_connected_ms: None,
                };
                let mut contact = contacts::sanitize(contact).map_err(|_| "invalid_address")?;
                self.saved(self.shared.contacts.update(|list| {
                    // Tags are set on the desktop; keep them if this file ever has any.
                    if let Some(old) = list.iter().find(|c| c.peer_id == contact.peer_id) {
                        contact.tags = old.tags.clone();
                    }
                    contacts::upsert(list, contact);
                    Ok(())
                }))
            }
            // From Home: the address book entry and the recent session both go.
            "removeDevice" => {
                let peer = text("address");
                let contacts = self.shared.contacts.modify(|list| contacts::remove(list, &peer));
                let recents = self.shared.recent.modify(|list| recent::remove(list, &peer));
                self.saved(contacts.and(recents))
            }
            "setLanguage" => {
                let language = text("language");
                if !["km", "en"].contains(&language.as_str()) {
                    return Err("invalid_value");
                }
                self.setting(|s| s.language = language)
            }
            "setDeviceName" => {
                let name = clean_name(&text("name")).unwrap_or_default();
                let reply = self.setting(|s| s.device_name = name);
                self.service.set_local_info(self.shared.peer_info());
                reply
            }
            // Empty: back to KOOMPI's own server.
            "setServer" => {
                let typed = text("server");
                let server = if typed.trim().is_empty() { DEFAULT_SERVER.into() } else { typed };
                let server = normalize_server(&server).map_err(|_| "invalid_server")?;
                let reply = self.setting(|s| s.server = server.clone());
                self.service.set_server(server);
                reply
            }
            "setClipboardSync" => {
                let on = flag("on");
                let _ = self.with_session(|id| self.service.set_clipboard_sync(id, on));
                self.setting(|s| s.clipboard_sync = on)
            }
            "setTrackpad" => self.setting(|s| s.trackpad = flag("on")),
            "setQuality" => {
                let value = text("quality");
                let quality = quality(&value).ok_or("invalid_value")?;
                let _ = self.with_session(|id| self.service.set_quality(id, quality));
                self.setting(|s| s.quality = value)
            }
            "resume" => {
                self.shared.resume(&self.service);
                Ok(Value::Bool(true))
            }
            _ => Err("unknown_command"),
        }
    }

    fn with_session(&self, run: impl FnOnce(&str) -> kr_session::Result<()>) -> Result<Value, Refusal> {
        let id = lock(&self.shared.model).session.as_ref().map(|s| s.view.id.clone()).ok_or("no_session")?;
        run(&id).map(|()| Value::Bool(true)).map_err(|e| {
            tracing::debug!(error = %e, "command refused");
            "not_now"
        })
    }

    fn setting(&self, change: impl FnOnce(&mut Settings)) -> Result<Value, Refusal> {
        self.saved(self.shared.settings.update(|s| {
            change(s);
            Ok(())
        }))
    }

    /// Publish a change that was written to disk.
    fn saved<T>(&self, result: Result<T, String>) -> Result<Value, Refusal> {
        result.map_err(|_| "not_saved")?;
        self.shared.change(|_| {});
        Ok(Value::Bool(true))
    }

    /// Say goodbye to the other side; it would otherwise wait 20 s for a dead peer.
    pub fn stop(&self) {
        self.shared.close_session(&self.service);
        self.service.shutdown();
    }
}

fn quality(name: &str) -> Option<Quality> {
    match name {
        "speed" => Some(Quality::Speed),
        "balanced" => Some(Quality::Balanced),
        "best" => Some(Quality::Best),
        _ => None,
    }
}

impl Shared {
    fn server(&self) -> String {
        self.config.server.clone().unwrap_or_else(|| self.settings.read(|s| s.server.clone()))
    }

    fn device_name(&self) -> String {
        let chosen = self.settings.read(|s| clean_name(&s.device_name));
        chosen.or_else(|| clean_name(&self.config.device_name)).unwrap_or_else(|| "KOOMPI Remote".into())
    }

    fn peer_info(&self) -> PeerInfo {
        PeerInfo {
            display_name: self.device_name(),
            os: self.config.os.clone(),
            app_version: self.config.version.clone(),
        }
    }

    fn change(&self, edit: impl FnOnce(&mut Model)) {
        let mut model = lock(&self.model);
        edit(&mut model);
        self.publish(&mut model);
    }

    fn publish(&self, model: &mut Model) {
        model.revision += 1;
        self.changed.notify_all();
    }

    fn document(&self, model: &Model) -> RemoteState {
        let settings = self.settings.get();
        let server = self.server();
        RemoteState {
            revision: model.revision,
            network: model.network,
            default_server: server == DEFAULT_SERVER,
            server,
            device_name: self.device_name(),
            language: settings.language,
            clipboard_sync: settings.clipboard_sync,
            trackpad: settings.trackpad,
            quality: settings.quality,
            fingerprint: self.fingerprint.clone(),
            version: self.config.version.clone(),
            devices: self.contacts.read(|c| self.recent.read(|r| devices(c, r))),
            session: model.session.as_ref().map(|s| s.view.clone()),
        }
    }

    /// Ask `peer` for a session. It continues the one on screen, if there is one.
    fn connect(&self, service: &Service, peer: PeerId, password: Option<String>) -> Result<Value, Refusal> {
        // The pin is always enforced: a computer with another key fails with
        // `identity_changed` before anything is sent to it.
        let expected_key = self.known_keys.read(|keys| known_keys::expected_key(keys, peer));
        let options = ConnectOptions { password: password.clone(), expected_key, ..ConnectOptions::default() };
        let (screen, sink) = screen().map_err(|_| "other")?;
        // Held across `connect_with`, so the pump can't see the new session's
        // events before the session is in the model.
        let mut model = lock(&self.model);
        let snapshot = service.connect_with(peer, options).map_err(|e| match e {
            SessionError::SelfConnect => "self_connect",
            SessionError::Offline => "offline",
            _ => "other",
        })?;
        let mut session = Current::new(peer, &snapshot, screen, password);
        if let Some(old) = model.session.take() {
            old.screen.close();
            let id = old.view.id.clone();
            session.continue_from(old, service);
            let _ = service.disconnect(&id);
        }
        model.epoch += 1;
        model.session = Some(session);
        self.publish(&mut model);
        drop(model);
        let _ = service.attach_video(&snapshot.id, sink);
        if !self.settings.read(|s| s.clipboard_sync) {
            let _ = service.set_clipboard_sync(&snapshot.id, false);
        }
        Ok(Value::Bool(true))
    }

    /// Connect to the same computer, with the password typed before.
    fn connect_again(&self, service: &Service) -> Result<Value, Refusal> {
        let (peer, password) =
            lock(&self.model).session.as_ref().map(|s| (s.peer, s.password.clone())).ok_or("no_session")?;
        self.connect(service, peer, password)
    }

    /// End the session, or put away one that has ended.
    fn close_session(&self, service: &Service) {
        let mut ended = None;
        self.change(|m| ended = m.session.take());
        if let Some(session) = ended {
            session.screen.close();
            let _ = service.disconnect(&session.view.id);
        }
    }

    /// The app is in front again.
    fn resume(&self, service: &Service) {
        let live = {
            let mut model = lock(&self.model);
            model.resumed_ms = now_ms();
            model.session.as_ref().is_some_and(|s| s.connected)
        };
        let recent =
            |m: &Model, now: u64| m.session.as_ref().is_some_and(|s| now.saturating_sub(s.lost_ms) < RESTORE_WITHIN_MS);
        // Sockets rarely survive being suspended, so register at once instead
        // of waiting for the ping timeout.
        if !self.restore(service, recent) && !live {
            service.set_server(self.server());
        }
    }

    /// Bring a lost session back if `wanted`: register with the server again,
    /// then connect (see [`apply`]).
    fn restore(&self, service: &Service, wanted: impl Fn(&Model, u64) -> bool) -> bool {
        let mut model = lock(&self.model);
        let now = now_ms();
        if !wanted(&model, now) {
            return false;
        }
        let Some(session) = model.session.as_mut().filter(|s| s.lost()) else { return false };
        session.restore();
        self.publish(&mut model);
        drop(model);
        service.set_server(self.server());
        true
    }

    fn stop_restoring(&self) {
        self.change(|m| {
            if let Some(s) = m.session.as_mut().filter(|s| s.restore_until.is_some_and(|at| at <= Instant::now())) {
                s.restore_until = None;
                s.view.state = "failed";
                s.view.reason = "server_unreachable".into();
            }
        });
    }

    /// First time connected: pin the verified key and remember the computer.
    fn remember(&self, snap: &SessionSnapshot) {
        let now = now_ms();
        let peer = snap.peer_id.to_string();
        let mut results = Vec::new();
        if let Some(key) = &snap.peer_key {
            results.push(
                self.known_keys.modify(|keys| known_keys::record(keys, snap.peer_id, key, now) != PinOutcome::Mismatch),
            );
        }
        results.push(self.recent.modify(|list| {
            recent::touch(list, &peer, snap.peer_name.clone(), snap.peer_os.clone(), now);
            true
        }));
        results.push(self.contacts.modify(|list| contacts::touch(list, &peer, now)));
        for error in results.into_iter().filter_map(Result::err) {
            tracing::warn!(%error, "connection not remembered");
        }
    }
}

/// Apply the service's events to the model until the service stops.
async fn pump(shared: Arc<Shared>, service: Service, mut events: mpsc::UnboundedReceiver<ServiceEvent>) {
    loop {
        // Restoring starts by registering again, so its first event gets us here.
        let deadline = lock(&shared.model).session.as_ref().and_then(|s| s.restore_until);
        let event = match deadline {
            Some(at) => match tokio::time::timeout_at(at.into(), events.recv()).await {
                Ok(event) => event,
                Err(_) => {
                    shared.stop_restoring();
                    continue;
                }
            },
            None => events.recv().await,
        };
        match event {
            Some(event) => apply(&shared, &service, event),
            None => return,
        }
    }
}

fn apply(shared: &Shared, service: &Service, event: ServiceEvent) {
    // Runs `edit` on the current session if the event is about it.
    let edit = |id: &str, edit: &mut dyn FnMut(&mut Current)| {
        let mut model = lock(&shared.model);
        if let Some(current) = model.session.as_mut().filter(|s| s.view.id == id) {
            edit(current);
            shared.publish(&mut model);
        }
    };
    match event {
        ServiceEvent::NetStatus(status) => {
            let mut restoring = false;
            shared.change(|m| {
                m.network = match status {
                    NetStatus::Offline => "offline",
                    NetStatus::Connecting => "connecting",
                    NetStatus::Online(_) => "online",
                };
                restoring = m.session.as_ref().is_some_and(|s| s.restore_until.is_some());
            });
            if restoring && matches!(status, NetStatus::Online(_)) {
                // Refused only while offline again: the next `Online` retries.
                let _ = shared.connect_again(service);
            }
        }
        ServiceEvent::SessionUpdated(snap) => {
            let first = snap.state == SessionState::Connected
                && lock(&shared.model).session.as_ref().is_some_and(|s| s.view.id == snap.id && !s.connected);
            if first {
                // Before the app shows the session: once a computer has been
                // seen, its key must stay pinned, whatever happens next.
                shared.remember(&snap);
                if let Some(q) = shared.settings.read(|s| quality(&s.quality)) {
                    let _ = service.set_quality(&snap.id, q);
                }
            }
            let mut outbox = Vec::new();
            let mut lost = false;
            edit(&snap.id, &mut |s| {
                s.connected = snap.state == SessionState::Connected;
                s.known |= s.connected;
                if s.connected {
                    outbox = std::mem::take(&mut s.outbox);
                }
                // Being restored: the old session has nothing more to say.
                if s.restore_until.is_none() {
                    s.view.apply(&snap);
                }
                if snap.state.is_ended() {
                    s.screen.close();
                    s.lost_ms = now_ms();
                    lost = s.lost();
                }
            });
            if !outbox.is_empty() {
                let _ = service.send_files(&snap.id, outbox);
            }
            if lost {
                shared.restore(service, |m, now| now.saturating_sub(m.resumed_ms) < NOTICED_LATE_MS);
            }
        }
        ServiceEvent::Displays { session_id, displays, active } => edit(&session_id, &mut |s| {
            s.view.active_display = active;
            s.view.displays = displays
                .iter()
                .map(|d| Display {
                    index: d.index,
                    name: d.name.clone(),
                    width: d.width,
                    height: d.height,
                    primary: d.primary,
                })
                .collect();
        }),
        ServiceEvent::Stats { session_id, fps, kbps, latency_ms } => edit(&session_id, &mut |s| {
            s.view.fps = fps.round() as u32;
            s.view.kbps = kbps.round() as u32;
            s.view.latency_ms = latency_ms.map_or(-1, i64::from);
        }),
        ServiceEvent::Chat { session_id, from_me, text, ts_ms } => edit(&session_id, &mut |s| {
            s.view.messages.push(Message { id: s.next_message, from_me, text: text.clone(), sent_ms: ts_ms });
            s.next_message += 1;
            let extra = s.view.messages.len().saturating_sub(MAX_MESSAGES);
            s.view.messages.drain(..extra);
            s.view.unread += u32::from(!from_me);
        }),
        ServiceEvent::Transfer(info) => edit(&info.session_id, &mut |s| s.update(Transfer::from(&info))),
        // Wakes the native side, which then calls `take_clipboard`.
        ServiceEvent::Clipboard { .. } => shared.change(|_| {}),
        ServiceEvent::ServerError { message } => tracing::warn!(message, "server error"),
        _ => {}
    }
}

/// Empty `dir`, for copies of files picked in an earlier run.
pub fn clear_folder(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let _ = std::fs::remove_file(entry.path());
    }
}

/// `{"error": code}`, for calls made before the app has started.
#[derive(Serialize)]
pub struct Failure {
    pub error: Refusal,
}
