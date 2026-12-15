//! Process-wide state shared by commands, the event pump and video sinks.

use std::ops::Deref;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use kr_session::{ConnectOptions, Identity, NetStatus, PeerId, Role, Service, SessionSnapshot};
use tauri::{AppHandle, Emitter};

use crate::dto::{LocalInfo, NetworkStatus, NotificationLabels, Settings, event};
use crate::known_keys::{self, KnownKeys, PinOutcome};
use crate::problems::Problems;
use crate::settings::{StoredSettings, normalize_server};
use crate::store::{JsonStore, lock, now_ms};
use crate::usage::{self, Usage};
use crate::video::VideoRoutes;
use crate::{contacts, recent};

/// Longest the app waits at exit for sessions to close cleanly.
pub const SHUTDOWN_GRACE: Duration = Duration::from_millis(500);

/// Received files remembered for "Show in folder" after their session is gone.
const MAX_RECEIVED: usize = 500;

/// Cheap to clone; registered with `app.manage`.
#[derive(Clone)]
pub struct AppState(pub Arc<Shared>);

impl Deref for AppState {
    type Target = Shared;
    fn deref(&self) -> &Shared {
        &self.0
    }
}

pub struct Shared {
    pub identity: Arc<Identity>,
    pub os: String,
    pub app_version: String,
    pub settings: JsonStore<StoredSettings>,
    pub contacts: JsonStore<Vec<crate::dto::Contact>>,
    pub recent: JsonStore<Vec<crate::dto::RecentSession>>,
    /// Pinned identity keys of devices we connected to (see [`known_keys`]).
    pub known_keys: JsonStore<KnownKeys>,
    /// Anonymous usage counts (`usage.json`, ARCHITECTURE §5.6).
    pub usage: Usage,
    /// Problem reports waiting to be sent (`problems.json`, ARCHITECTURE §5.7).
    pub problems: Problems,
    /// `Err` holds why the session service could not start (the UI still
    /// opens; settings / contacts / recent keep working).
    service: Result<Service, String>,
    /// Sticky: the ID the rendezvous server last registered us under.
    registered: Mutex<Option<PeerId>>,
    pub video: VideoRoutes,
    /// Notification text in the UI's language (`set_notification_labels`);
    /// `None` until the UI sends it.
    notification_labels: Mutex<Option<NotificationLabels>>,
    /// Files received this run, `(session, transfer) -> path`, newest last, so
    /// "Show in folder" keeps working after their session is gone.
    received: Mutex<std::collections::VecDeque<((String, u32), PathBuf)>>,
}

/// Everything loaded from the profile's data dir.
pub struct Stores {
    pub settings: JsonStore<StoredSettings>,
    pub contacts: JsonStore<Vec<crate::dto::Contact>>,
    pub recent: JsonStore<Vec<crate::dto::RecentSession>>,
    pub known_keys: JsonStore<KnownKeys>,
    pub usage: Usage,
    pub problems: Problems,
}

impl Stores {
    pub fn open(dir: &Path) -> Self {
        let path = dir.join("settings.json");
        let first_run = !path.exists();
        let settings = JsonStore::open(path, StoredSettings::default);
        // Persist the defaults on first run (keeps the host-name based display
        // name stable) and repair hand-edited values.
        let current = settings.get();
        let repaired = current.clone().normalized();
        if first_run || current != repaired {
            let _ = settings.update(|s| {
                *s = repaired;
                Ok(())
            });
        }
        let usage = Usage::open(dir.join("usage.json"), settings.read(|s| s.usage_counts));
        Self {
            settings,
            contacts: JsonStore::open(dir.join("contacts.json"), Vec::new),
            recent: JsonStore::open(dir.join("recent.json"), Vec::new),
            known_keys: JsonStore::open(dir.join("known_keys.json"), KnownKeys::new),
            usage,
            problems: Problems::open(dir),
        }
    }
}

impl AppState {
    pub fn new(
        identity: Arc<Identity>,
        os: String,
        app_version: String,
        stores: Stores,
        service: Result<Service, String>,
    ) -> Self {
        Self(Arc::new(Shared {
            identity,
            os,
            app_version,
            settings: stores.settings,
            contacts: stores.contacts,
            recent: stores.recent,
            known_keys: stores.known_keys,
            usage: stores.usage,
            problems: stores.problems,
            service,
            registered: Mutex::new(None),
            video: VideoRoutes::default(),
            notification_labels: Mutex::new(None),
            received: Mutex::new(std::collections::VecDeque::new()),
        }))
    }
}

impl Shared {
    pub fn service(&self) -> Result<&Service, String> {
        self.service.as_ref().map_err(|e| format!("Remote sessions are unavailable: {e}"))
    }

    pub fn service_opt(&self) -> Option<&Service> {
        self.service.as_ref().ok()
    }

    /// `LocalInfo` for a known network status.
    pub fn local_info_for(&self, status: &NetStatus) -> LocalInfo {
        let id = {
            let mut registered = lock(&self.registered);
            if let NetStatus::Online(id) = status {
                *registered = Some(*id);
            }
            *registered
        };
        let settings = self.settings.get();
        LocalInfo {
            id: id.map(|id| id.to_string()),
            status: NetworkStatus::from(status),
            display_name: settings.display_name,
            os: self.os.clone(),
            app_version: self.app_version.clone(),
            server: normalize_server(&settings.server).unwrap_or(settings.server),
            fingerprint: self.identity.fingerprint(),
        }
    }

    pub fn local_info(&self) -> LocalInfo {
        let status = self.service_opt().map(Service::net_status).unwrap_or(NetStatus::Offline);
        self.local_info_for(&status)
    }

    pub fn ui_settings(&self) -> Settings {
        self.settings.read(StoredSettings::to_ui)
    }

    /// Push a settings change to the running service and tell the UI.
    pub fn apply_settings_change(&self, app: &AppHandle, before: &StoredSettings, after: &StoredSettings) {
        if let Some(service) = self.service_opt() {
            if before.server != after.server {
                service.set_server(after.server.clone());
            }
            if before.host_policy() != after.host_policy() {
                service.set_host_policy(after.host_policy());
            }
            if before.display_name != after.display_name {
                service.set_local_info(after.peer_info(&self.os, &self.app_version));
            }
        }
        if before.server != after.server || before.display_name != after.display_name {
            emit(app, event::LOCAL_INFO, self.local_info());
        }
        if before.usage_counts != after.usage_counts {
            // Off: stops at once and deletes the pending counts.
            self.usage.set_enabled(after.usage_counts);
        }
    }

    /// A viewer session just reached `Connected`.
    pub fn record_connection(&self, snap: &SessionSnapshot) {
        self.pin_peer_key(snap);
        let now = now_ms();
        let peer = snap.peer_id.to_string();
        if let Err(e) = self.recent.update(|list| {
            recent::touch(list, &peer, snap.peer_name.clone(), snap.peer_os.clone(), now);
            Ok(())
        }) {
            log::warn!("recent sessions not updated: {e}");
        }
        if let Err(e) = self.contacts.modify(|list| contacts::touch(list, &peer, now)) {
            log::warn!("contact not updated: {e}");
        }
    }

    /// Options for every viewer connect: the password plus the peer's pinned
    /// key, so a device presenting another key fails with `identity_changed`.
    pub fn connect_options(&self, target: PeerId, password: Option<String>) -> ConnectOptions {
        let expected_key = self.known_keys.read(|keys| known_keys::expected_key(keys, target));
        ConnectOptions { password, expected_key, ..ConnectOptions::default() }
    }

    /// Start a viewer session. The only way the app connects (UI `connect`,
    /// retries, launch argument), so the pin is always enforced.
    pub fn connect_viewer(&self, target: PeerId, password: Option<String>) -> Result<SessionSnapshot, String> {
        let options = self.connect_options(target, password);
        self.service()?.connect_with(target, options).map_err(|e| {
            // Refused before a session existed (not registered, own ID): a failed attempt.
            if let Some(code) = usage::connect_error_code(&e) {
                self.usage.connect_failed(code);
            }
            user_error(e)
        })
    }

    /// Trust on first use: pin the verified key of a viewer session's peer the
    /// first time it connects; refresh `lastSeenMs` afterwards. Host-side
    /// sessions are never pinned.
    pub fn pin_peer_key(&self, snap: &SessionSnapshot) {
        if snap.role != Role::Viewer {
            return;
        }
        let Some(key) = snap.peer_key else {
            log::warn!("connected to {} without a verified key; nothing pinned", snap.peer_id);
            return;
        };
        let now = now_ms();
        let mut outcome = None;
        let saved = self.known_keys.modify(|keys| {
            let o = known_keys::record(keys, snap.peer_id, &key, now);
            outcome = Some(o);
            o != PinOutcome::Mismatch
        });
        match (saved, outcome) {
            (Err(e), _) => log::warn!("identity key of {} not saved: {e}", snap.peer_id),
            (Ok(_), Some(PinOutcome::Pinned)) => log::info!("pinned the identity key of {}", snap.peer_id),
            (Ok(_), Some(PinOutcome::Mismatch)) => {
                log::warn!("{} connected with a key other than its pinned one; pin kept", snap.peer_id)
            }
            _ => {}
        }
    }

    /// Drop the pin of `peer` (after the user confirmed an `identity_changed`
    /// warning); the next connection pins the new key.
    pub fn forget_peer_key(&self, peer: PeerId) -> Result<(), String> {
        let removed = self.known_keys.modify(|keys| known_keys::forget(keys, peer))?;
        if removed {
            log::info!("forgot the pinned identity key of {peer}");
        }
        Ok(())
    }

    /// Remember where a received file was saved (at most [`MAX_RECEIVED`]).
    pub fn remember_received(&self, session_id: &str, transfer_id: u32, path: PathBuf) {
        let mut received = lock(&self.received);
        received.retain(|(key, _)| key.0 != session_id || key.1 != transfer_id);
        received.push_back(((session_id.to_string(), transfer_id), path));
        while received.len() > MAX_RECEIVED {
            received.pop_front();
        }
    }

    /// Where a file received this run was saved: the service's record while the
    /// session exists, then the app's own.
    pub fn received_file(&self, session_id: &str, transfer_id: u32) -> Option<PathBuf> {
        self.service_opt().and_then(|s| s.received_file(session_id, transfer_id)).or_else(|| {
            lock(&self.received)
                .iter()
                .rev()
                .find(|(key, _)| key.0 == session_id && key.1 == transfer_id)
                .map(|(_, path)| path.clone())
        })
    }

    pub fn set_notification_labels(&self, labels: NotificationLabels) {
        *lock(&self.notification_labels) = Some(labels);
    }

    /// Body of the notification for a received file: the UI's `fileReceived`
    /// text with `{file}` replaced, or just the file name before the UI has
    /// sent its labels.
    pub fn file_received_text(&self, file: &str) -> String {
        match &*lock(&self.notification_labels) {
            Some(labels) if labels.file_received.contains("{file}") => labels.file_received.replace("{file}", file),
            Some(labels) if !labels.file_received.trim().is_empty() => {
                format!("{} {file}", labels.file_received.trim())
            }
            _ => file.to_string(),
        }
    }

    pub fn store_thumbnail(&self, peer: PeerId, data_url: String) {
        let peer = peer.to_string();
        if let Err(e) = self.recent.update(|list| {
            recent::set_thumbnail(list, &peer, data_url, now_ms());
            Ok(())
        }) {
            log::warn!("thumbnail not saved: {e}");
        }
    }

    /// App exit: drop every video channel and close all sessions. Waits up to
    /// [`SHUTDOWN_GRACE`] for live sessions to send `Close`, so peers see the
    /// session end now instead of after their 20 s dead-peer timeout.
    pub fn shutdown(&self) {
        self.video.close_all();
        let Some(service) = self.service_opt() else { return };
        service.shutdown();
        let any_live = || service.sessions().iter().any(|s| crate::dto::is_live(s.state));
        let deadline = Instant::now() + SHUTDOWN_GRACE;
        while Instant::now() < deadline && any_live() {
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

/// Emit an event to the UI, logging (not failing) on error.
pub fn emit<S: serde::Serialize + Clone>(app: &AppHandle, name: &str, payload: S) {
    if let Err(e) = app.emit(name, payload) {
        log::warn!("emit {name} failed: {e}");
    }
}

/// User-facing error text: the error's message with a capital first letter.
pub fn user_error(e: impl std::fmt::Display) -> String {
    let s = e.to_string();
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => "Unknown error".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_error_capitalizes() {
        assert_eq!(user_error("no such session: x"), "No such session: x");
        assert_eq!(user_error(""), "Unknown error");
    }

    #[test]
    fn stores_open_repairs_settings() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("settings.json"), r#"{"displayName": "  ", "server": "bad server"}"#).unwrap();
        let stores = Stores::open(dir.path());
        let s = stores.settings.get();
        assert!(!s.display_name.trim().is_empty());
        assert_eq!(s.server, crate::settings::DEFAULT_SERVER);
        assert!(stores.contacts.get().is_empty());
        assert!(stores.recent.get().is_empty());
    }

    #[test]
    fn local_info_tracks_registration() {
        let dir = tempfile::tempdir().unwrap();
        let identity = Arc::new(Identity::generate().unwrap());
        let state = AppState::new(
            identity.clone(),
            "macOS 15.2".into(),
            "0.1.0".into(),
            Stores::open(dir.path()),
            Err("skeleton".into()),
        );
        let info = state.local_info();
        assert_eq!(info.id, None);
        assert_eq!(info.status, NetworkStatus::Offline);
        assert_eq!(info.server, crate::settings::DEFAULT_SERVER);
        assert_eq!(info.fingerprint, identity.fingerprint());

        let id = identity.peer_id();
        let online = state.local_info_for(&NetStatus::Online(id));
        assert_eq!(online.id, Some(id.to_string()));
        assert_eq!(online.status, NetworkStatus::Online);
        // the ID stays known while reconnecting
        let again = state.local_info_for(&NetStatus::Connecting);
        assert_eq!(again.id, Some(id.to_string()));
        assert_eq!(again.status, NetworkStatus::Connecting);

        assert!(matches!(state.service(), Err(e) if e.contains("skeleton")));
    }

    #[test]
    fn record_connection_updates_recent_and_contacts() {
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::new(
            Arc::new(Identity::generate().unwrap()),
            "macOS".into(),
            "0.1.0".into(),
            Stores::open(dir.path()),
            Err("skeleton".into()),
        );
        state
            .contacts
            .update(|l| {
                l.push(crate::dto::Contact {
                    peer_id: "482113907".into(),
                    alias: "Office".into(),
                    tags: vec![],
                    favorite: false,
                    last_connected_ms: None,
                });
                Ok(())
            })
            .unwrap();
        let snap = SessionSnapshot {
            id: "s".into(),
            role: kr_session::Role::Viewer,
            peer_id: PeerId::new(482_113_907).unwrap(),
            peer_name: Some("Office iMac".into()),
            peer_os: Some("macOS 15.2".into()),
            state: kr_session::SessionState::Connected,
            reason: None,
            reason_code: None,
            attempts_left: None,
            peer_key: Some([5; 32]),
            peer_fingerprint: Some("fp".into()),
            granted: None,
            started_ms: 1,
        };
        state.record_connection(&snap);
        state.store_thumbnail(snap.peer_id, "data:image/jpeg;base64,AA".into());

        let recent = state.recent.get();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].peer_name.as_deref(), Some("Office iMac"));
        assert_eq!(recent[0].thumbnail.as_deref(), Some("data:image/jpeg;base64,AA"));
        assert!(state.contacts.get()[0].last_connected_ms.is_some());
        // persisted
        let reopened = Stores::open(dir.path());
        assert_eq!(reopened.recent.get(), recent);
    }

    fn test_state(dir: &Path) -> AppState {
        AppState::new(
            Arc::new(Identity::generate().unwrap()),
            "macOS".into(),
            "0.1.0".into(),
            Stores::open(dir),
            Err("skeleton".into()),
        )
    }

    fn connected(role: Role, key: Option<[u8; 32]>) -> SessionSnapshot {
        SessionSnapshot {
            id: "s".into(),
            role,
            peer_id: PeerId::new(731_554_208).unwrap(),
            peer_name: None,
            peer_os: None,
            state: kr_session::SessionState::Connected,
            reason: None,
            reason_code: None,
            attempts_left: None,
            peer_key: key,
            peer_fingerprint: None,
            granted: None,
            started_ms: 1,
        }
    }

    #[test]
    fn first_connection_pins_and_next_connect_expects_the_key() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let peer = PeerId::new(731_554_208).unwrap();

        let first = state.connect_options(peer, Some("secret".into()));
        assert_eq!(first.expected_key, None);
        assert_eq!(first.password.as_deref(), Some("secret"));

        state.record_connection(&connected(Role::Viewer, Some([7; 32])));
        let next = state.connect_options(peer, None);
        assert_eq!(next.expected_key, Some([7; 32]));
        assert_eq!(next.password, None);
        assert_eq!(next.requested, ConnectOptions::default().requested);

        // a later connection with the same key keeps the pin; survives a restart
        state.record_connection(&connected(Role::Viewer, Some([7; 32])));
        let reopened = test_state(dir.path());
        assert_eq!(reopened.connect_options(peer, None).expected_key, Some([7; 32]));

        // a different key never replaces the pin
        state.pin_peer_key(&connected(Role::Viewer, Some([8; 32])));
        assert_eq!(state.connect_options(peer, None).expected_key, Some([7; 32]));
    }

    #[test]
    fn host_sessions_and_keyless_sessions_are_not_pinned() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        state.pin_peer_key(&connected(Role::Host, Some([1; 32])));
        state.pin_peer_key(&connected(Role::Viewer, None));
        assert!(state.known_keys.get().is_empty());
        assert!(!dir.path().join("known_keys.json").exists());
    }

    #[test]
    fn forget_peer_key_clears_the_pin() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let peer = PeerId::new(731_554_208).unwrap();
        state.pin_peer_key(&connected(Role::Viewer, Some([3; 32])));
        assert_eq!(state.connect_options(peer, None).expected_key, Some([3; 32]));

        state.forget_peer_key(peer).unwrap();
        assert_eq!(state.connect_options(peer, None).expected_key, None);
        state.forget_peer_key(peer).unwrap(); // idempotent

        // the next connection pins the new key
        state.pin_peer_key(&connected(Role::Viewer, Some([4; 32])));
        assert_eq!(state.connect_options(peer, None).expected_key, Some([4; 32]));
    }

    #[test]
    fn received_files_are_remembered_after_their_session() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        assert_eq!(state.received_file("s1", 1), None);
        state.remember_received("s1", 1, PathBuf::from("/d/a.txt"));
        state.remember_received("s2", 1, PathBuf::from("/d/b.txt"));
        state.remember_received("s1", 1, PathBuf::from("/d/a (1).txt"));
        assert_eq!(state.received_file("s1", 1), Some(PathBuf::from("/d/a (1).txt")));
        assert_eq!(state.received_file("s2", 1), Some(PathBuf::from("/d/b.txt")));
        for n in 0..MAX_RECEIVED as u32 {
            state.remember_received("s3", n, PathBuf::from(format!("/d/{n}")));
        }
        assert_eq!(state.received_file("s1", 1), None, "oldest entries are dropped");
        assert_eq!(state.received_file("s3", 0), Some(PathBuf::from("/d/0")));
    }

    #[test]
    fn file_received_text_uses_the_ui_labels() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        assert_eq!(state.file_received_text("report (1).pdf"), "report (1).pdf");
        state.set_notification_labels(NotificationLabels { file_received: "បានទទួល {file}".into() });
        assert_eq!(state.file_received_text("report (1).pdf"), "បានទទួល report (1).pdf");
        state.set_notification_labels(NotificationLabels { file_received: "Received {file} ({file})".into() });
        assert_eq!(state.file_received_text("a.txt"), "Received a.txt (a.txt)");
        // a label without the placeholder still names the file
        state.set_notification_labels(NotificationLabels { file_received: "File received:".into() });
        assert_eq!(state.file_received_text("a.txt"), "File received: a.txt");
        state.set_notification_labels(NotificationLabels { file_received: " ".into() });
        assert_eq!(state.file_received_text("a.txt"), "a.txt");
    }

    #[test]
    fn connect_viewer_without_service_is_a_clean_error() {
        let dir = tempfile::tempdir().unwrap();
        let state = test_state(dir.path());
        let err = state.connect_viewer(PeerId::new(731_554_208).unwrap(), None).unwrap_err();
        assert!(err.starts_with("Remote sessions are unavailable"), "{err}");
    }
}
