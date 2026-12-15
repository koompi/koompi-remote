//! JSON shapes of the frontend bridge, mirroring
//! `apps/desktop/src/lib/bridge/contract.ts` (the source of truth), plus the
//! conversions to and from the kr-session / kr-proto types.

use kr_proto::session as proto;
use kr_session::{NetStatus, PeerId, ReasonCode, Role, SessionSnapshot, SessionState as CoreState, TransferInfo};
use serde::{Deserialize, Deserializer, Serialize};

/// Event names (`Events` in contract.ts).
pub mod event {
    pub const LOCAL_INFO: &str = "local-info";
    pub const SESSION_UPDATED: &str = "session-updated";
    pub const SESSION_DISPLAYS: &str = "session-displays";
    pub const SESSION_STATS: &str = "session-stats";
    pub const SESSION_CHAT: &str = "session-chat";
    pub const SESSION_CLIPBOARD: &str = "session-clipboard";
    pub const INCOMING_REQUEST: &str = "incoming-request";
    pub const INCOMING_CANCELLED: &str = "incoming-cancelled";
    pub const AUTH_FAILED: &str = "auth-failed";
    /// A menu bar item the UI handles (menu.rs).
    pub const MENU_COMMAND: &str = "menu-command";
    pub const OPEN_CHAT: &str = "open-chat";
    pub const FILE_TRANSFER: &str = "file-transfer";
    pub const OPEN_FILES: &str = "open-files";
    /// Automatic updates (updater.rs).
    pub const UPDATE_STATUS: &str = "update-status";
}

// ---------------------------------------------------------------- shared types

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkStatus {
    Offline,
    Connecting,
    Online,
}

impl From<&NetStatus> for NetworkStatus {
    fn from(status: &NetStatus) -> Self {
        match status {
            NetStatus::Offline => Self::Offline,
            NetStatus::Connecting => Self::Connecting,
            NetStatus::Online(_) => Self::Online,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalInfo {
    /// `null` until the rendezvous server has registered us.
    pub id: Option<String>,
    pub status: NetworkStatus,
    pub display_name: String,
    pub os: String,
    pub app_version: String,
    /// Canonical address of the rendezvous server in use: `host:port`, or
    /// `wss://host[:port][/base]` behind an HTTPS proxy.
    pub server: String,
    pub fingerprint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Quality {
    Speed,
    #[default]
    Balanced,
    Best,
}

impl From<Quality> for proto::Quality {
    fn from(q: Quality) -> Self {
        match q {
            Quality::Speed => Self::Speed,
            Quality::Balanced => Self::Balanced,
            Quality::Best => Self::Best,
        }
    }
}

impl From<proto::Quality> for Quality {
    fn from(q: proto::Quality) -> Self {
        match q {
            proto::Quality::Speed => Self::Speed,
            proto::Quality::Balanced => Self::Balanced,
            proto::Quality::Best => Self::Best,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePref {
    #[default]
    System,
    Light,
    Dark,
}

/// UI language (contract.ts `Language`). Khmer is the default (ARCHITECTURE §6.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    Km,
    En,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Permissions {
    pub view: bool,
    pub control_input: bool,
    pub clipboard: bool,
    pub file_transfer: bool,
}

impl Default for Permissions {
    /// Default for new installs: everything, file transfer included (existing
    /// installs get it once, see `StoredSettings::normalized`).
    fn default() -> Self {
        Self { view: true, control_input: true, clipboard: true, file_transfer: true }
    }
}

impl From<Permissions> for proto::Permissions {
    fn from(p: Permissions) -> Self {
        Self { view: p.view, control_input: p.control_input, clipboard: p.clipboard, file_transfer: p.file_transfer }
    }
}

impl From<proto::Permissions> for Permissions {
    fn from(p: proto::Permissions) -> Self {
        Self { view: p.view, control_input: p.control_input, clipboard: p.clipboard, file_transfer: p.file_transfer }
    }
}

/// `Settings` as the UI sees it. The stored form is [`crate::settings::StoredSettings`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub display_name: String,
    pub server: String,
    /// Derived from the stored hash; ignored when the UI sends it back.
    #[serde(default)]
    pub unattended_password_set: bool,
    pub always_ask: bool,
    pub default_permissions: Permissions,
    pub quality: Quality,
    pub theme: ThemePref,
    pub language: Language,
    pub accept_incoming: bool,
    /// Send anonymous usage counts to KOOMPI (ARCHITECTURE §5.6).
    pub usage_counts: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Contact {
    pub peer_id: String,
    #[serde(default)]
    pub alias: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub last_connected_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentSession {
    pub peer_id: String,
    #[serde(default)]
    pub peer_name: Option<String>,
    #[serde(default)]
    pub os: Option<String>,
    pub last_connected_ms: u64,
    /// `data:image/jpeg;base64,...`
    #[serde(default)]
    pub thumbnail: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DisplayInfo {
    pub index: u32,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    pub primary: bool,
}

impl From<&proto::DisplayInfo> for DisplayInfo {
    fn from(d: &proto::DisplayInfo) -> Self {
        Self {
            index: d.index,
            name: d.name.clone(),
            width: d.width,
            height: d.height,
            scale: f64::from(d.scale_milli) / 1000.0,
            primary: d.primary,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionRole {
    Viewer,
    Host,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Connecting,
    Authenticating,
    AwaitingAccept,
    Connected,
    Closed,
    Failed,
}

impl From<CoreState> for SessionState {
    fn from(s: CoreState) -> Self {
        match s {
            CoreState::Connecting => Self::Connecting,
            CoreState::Authenticating => Self::Authenticating,
            CoreState::AwaitingAccept => Self::AwaitingAccept,
            CoreState::Connected => Self::Connected,
            CoreState::Closed => Self::Closed,
            CoreState::Failed => Self::Failed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub session_id: String,
    pub role: SessionRole,
    pub peer_id: String,
    pub peer_name: Option<String>,
    pub peer_os: Option<String>,
    pub state: SessionState,
    /// English diagnostic text (logs / tooltips); the UI localises `reason_code`.
    pub reason: Option<String>,
    /// contract.ts `SessionReasonCode` (`kr_session::ReasonCode::as_str`).
    pub reason_code: Option<&'static str>,
    /// With `wrong_password`: attempts the viewer has left.
    pub attempts_left: Option<u32>,
    /// Verified identity-key fingerprint of the peer once the secure channel is up.
    pub peer_fingerprint: Option<String>,
    pub granted: Option<Permissions>,
    pub started_ms: u64,
}

impl From<&SessionSnapshot> for SessionInfo {
    fn from(s: &SessionSnapshot) -> Self {
        Self {
            session_id: s.id.clone(),
            role: match s.role {
                Role::Viewer => SessionRole::Viewer,
                Role::Host => SessionRole::Host,
            },
            peer_id: s.peer_id.to_string(),
            peer_name: s.peer_name.clone(),
            peer_os: s.peer_os.clone(),
            state: s.state.into(),
            reason: s.reason.clone(),
            reason_code: s.reason_code.map(ReasonCode::as_str),
            attempts_left: s.attempts_left,
            peer_fingerprint: s.peer_fingerprint.clone(),
            granted: s.granted.map(Into::into),
            started_ms: s.started_ms,
        }
    }
}

/// `true` while a session is neither closed nor failed.
pub fn is_live(state: CoreState) -> bool {
    !matches!(state, CoreState::Closed | CoreState::Failed)
}

// ---------------------------------------------------------------- event payloads

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionStats {
    pub session_id: String,
    pub fps: f32,
    pub kbps: f32,
    pub latency_ms: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatFrom {
    Me,
    Peer,
}

/// The `open-chat` event: the user clicked a chat notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenChat {
    pub session_id: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub session_id: String,
    pub from: ChatFrom,
    pub text: String,
    pub ts: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingRequest {
    pub request_id: String,
    pub peer_id: String,
    pub peer_name: String,
    pub peer_os: String,
    pub requested: Permissions,
    /// ms since the epoch when Rust auto-declines (the UI's countdown).
    pub expires_ms: u64,
}

/// Host: someone entered a wrong unattended-access password.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthFailed {
    pub peer_id: String,
    pub peer_name: Option<String>,
    pub failures: u32,
    /// Password logins are paused until then (ms since the epoch).
    pub locked_until_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionDisplays {
    pub session_id: String,
    pub displays: Vec<DisplayInfo>,
    pub active: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionClipboard {
    pub session_id: String,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IncomingCancelled {
    pub request_id: String,
}

// ---------------------------------------------------------------- file transfer

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferDirection {
    Send,
    Receive,
}

impl From<kr_session::TransferDirection> for TransferDirection {
    fn from(d: kr_session::TransferDirection) -> Self {
        match d {
            kr_session::TransferDirection::Send => Self::Send,
            kr_session::TransferDirection::Receive => Self::Receive,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferState {
    Waiting,
    Active,
    Done,
    Failed,
    Cancelled,
}

impl From<kr_session::TransferState> for TransferState {
    fn from(s: kr_session::TransferState) -> Self {
        match s {
            kr_session::TransferState::Waiting => Self::Waiting,
            kr_session::TransferState::Active => Self::Active,
            kr_session::TransferState::Done => Self::Done,
            kr_session::TransferState::Failed => Self::Failed,
            kr_session::TransferState::Cancelled => Self::Cancelled,
        }
    }
}

/// The `file-transfer` event and the result of `send_files` /
/// `choose_files_to_send`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileTransfer {
    pub session_id: String,
    pub transfer_id: u32,
    pub direction: TransferDirection,
    pub name: String,
    pub size: u64,
    pub transferred: u64,
    pub state: TransferState,
    /// contract.ts `TransferReasonCode` (`kr_session::TransferReason::as_str`).
    pub reason_code: Option<&'static str>,
    /// Receive + done: the file name it was saved under. The full path stays
    /// in Rust (`reveal_transfer`).
    pub saved_name: Option<String>,
}

impl From<&TransferInfo> for FileTransfer {
    fn from(t: &TransferInfo) -> Self {
        Self {
            session_id: t.session_id.clone(),
            transfer_id: t.transfer_id,
            direction: t.direction.into(),
            name: t.name.clone(),
            size: t.size,
            transferred: t.transferred,
            state: t.state.into(),
            reason_code: t.reason.map(kr_session::TransferReason::as_str),
            saved_name: saved_name(t),
        }
    }
}

/// File name of a received file's saved path (never the folder).
pub fn saved_name(t: &TransferInfo) -> Option<String> {
    t.saved_path.as_deref().and_then(std::path::Path::file_name).map(|n| n.to_string_lossy().into_owned())
}

/// Notification text in the UI's language (`set_notification_labels`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationLabels {
    /// "{file}" is replaced by the saved file name.
    pub file_received: String,
}

/// The `open-files` event: the user clicked a "file received" notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenFiles {
    pub session_id: String,
}

// ---------------------------------------------------------------- automatic updates

/// contract.ts `UpdateState` (updater.rs, ARCHITECTURE §5.5).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Downloading,
    Ready,
    Installing,
    Error,
}

impl UpdateState {
    #[cfg(test)]
    pub const ALL: [Self; 7] =
        [Self::Idle, Self::Checking, Self::UpToDate, Self::Downloading, Self::Ready, Self::Installing, Self::Error];
}

/// contract.ts `UpdateErrorCode`. [`UpdateErrorCode::as_str`] is also what
/// `install_update` / `open_release_notes` reject with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateErrorCode {
    Offline,
    BadSignature,
    SessionActive,
    Failed,
}

impl UpdateErrorCode {
    #[cfg(test)]
    pub const ALL: [Self; 4] = [Self::Offline, Self::BadSignature, Self::SessionActive, Self::Failed];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Offline => "offline",
            Self::BadSignature => "bad_signature",
            Self::SessionActive => "session_active",
            Self::Failed => "failed",
        }
    }
}

/// The `update-status` event and the result of `get_update_status` /
/// `check_for_update`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub state: UpdateState,
    /// This app's version.
    pub current_version: String,
    /// The newer version while downloading / ready / installing.
    pub version: Option<String>,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub error_code: Option<UpdateErrorCode>,
    /// When the last check finished (ms since the epoch).
    pub checked_at: Option<u64>,
}

/// The result of `get_usage_report` (Settings: what usage counts are sent, usage.rs).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsagePreview {
    /// This build sends usage counts at all (false in development builds).
    pub sends: bool,
    /// Where reports go; `None` when this build never sends.
    pub destination: Option<String>,
    /// The next report exactly as it would be sent (pretty-printed JSON); `None` while no
    /// finished day is waiting or the switch is off.
    pub report: Option<String>,
    /// Today's counts so far in the report's `days` form (pretty-printed JSON); sent once
    /// the day is over.
    pub today: Option<String>,
}

// ---------------------------------------------------------------- problem reports

/// contract.ts `ShownError`: an error message the UI showed (kept in its memory only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShownError {
    /// When it was shown, ms since the epoch.
    pub at_ms: u64,
    /// English where the UI has it.
    pub text: String,
}

/// contract.ts `ProblemDraft`: what the person filled in (problems.rs).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemDraft {
    pub what: String,
    #[serde(default)]
    pub contact: String,
    #[serde(default)]
    pub include_remote_id: bool,
    #[serde(default)]
    pub last_errors: Vec<ShownError>,
}

/// The result of `preview_problem_report`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProblemPreview {
    /// The report exactly as Send would queue it now (pretty-printed JSON).
    pub report: String,
    /// This build sends problem reports (false in development builds without `KR_PROBLEMS_URL`).
    pub sends: bool,
    /// Where reports go; `None` when this build never sends.
    pub destination: Option<String>,
    /// Earlier reports still waiting to be sent.
    pub waiting: u32,
}

/// The result of `send_problem_report` (contract.ts `ProblemSendResult`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemSendResult {
    /// KOOMPI's admin has it (`201`, or `200` for a report it already had).
    Sent,
    /// Saved on this computer; sent later (offline, the admin busy, or a build that never sends).
    Queued,
}

// ---------------------------------------------------------------- peer ids

/// Parse a peer address as typed by the user ("123 456 789", "123-456-789").
pub fn parse_peer_id(input: &str) -> Result<PeerId, String> {
    input
        .parse::<PeerId>()
        .map_err(|_| "Invalid address: a KOOMPI Remote ID has 9 digits and doesn't start with 0".to_string())
}

/// Canonical 9-digit form when `input` is a valid ID, else the trimmed input
/// (so stale or hand-edited entries can still be removed).
pub fn canonical_peer_id(input: &str) -> String {
    input.parse::<PeerId>().map(|id| id.to_string()).unwrap_or_else(|_| input.trim().to_string())
}

// ---------------------------------------------------------------- input

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
    Back,
    Forward,
}

impl From<MouseButton> for proto::MouseButton {
    fn from(b: MouseButton) -> Self {
        match b {
            MouseButton::Left => Self::Left,
            MouseButton::Right => Self::Right,
            MouseButton::Middle => Self::Middle,
            MouseButton::Back => Self::Back,
            MouseButton::Forward => Self::Forward,
        }
    }
}

/// One UI input event. Numbers that are `null` in the JSON (what
/// `JSON.stringify` makes of `NaN`) are read as NaN and the event is dropped
/// by [`to_proto_events`] instead of failing the whole batch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum InputEvent {
    MouseMove {
        #[serde(deserialize_with = "lenient_f64")]
        x: f64,
        #[serde(deserialize_with = "lenient_f64")]
        y: f64,
    },
    MouseButton {
        button: MouseButton,
        down: bool,
        #[serde(deserialize_with = "lenient_f64")]
        x: f64,
        #[serde(deserialize_with = "lenient_f64")]
        y: f64,
    },
    Wheel {
        #[serde(deserialize_with = "lenient_f64")]
        dx: f64,
        #[serde(deserialize_with = "lenient_f64")]
        dy: f64,
    },
    Key {
        code: String,
        down: bool,
    },
    Text {
        text: String,
    },
    ReleaseAll,
}

fn lenient_f64<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::NAN))
}

/// Largest wheel delta per event, in CSS pixels (a few screens' worth).
pub const MAX_WHEEL_DELTA: f64 = 10_000.0;
/// Longest `KeyboardEvent.code` we pass on (real ones are < 25 chars).
const MAX_KEY_CODE_LEN: usize = 64;

/// Convert a UI batch to protocol events: coordinates are clamped to 0..1,
/// wheel deltas to ±[`MAX_WHEEL_DELTA`]; events with non-finite numbers, an
/// empty key code or empty text are dropped.
pub fn to_proto_events(events: Vec<InputEvent>) -> Vec<proto::InputEvent> {
    events.into_iter().filter_map(to_proto_event).collect()
}

fn to_proto_event(event: InputEvent) -> Option<proto::InputEvent> {
    Some(match event {
        InputEvent::MouseMove { x, y } => proto::InputEvent::MouseMove { x: unit(x)?, y: unit(y)? },
        InputEvent::MouseButton { button, down, x, y } => {
            proto::InputEvent::MouseButton { button: button.into(), down, x: unit(x)?, y: unit(y)? }
        }
        InputEvent::Wheel { dx, dy } => proto::InputEvent::Wheel { dx: wheel(dx)?, dy: wheel(dy)? },
        InputEvent::Key { code, down } => {
            if code.is_empty() || code.len() > MAX_KEY_CODE_LEN {
                return None;
            }
            proto::InputEvent::Key { code, down }
        }
        InputEvent::Text { text } => {
            if text.is_empty() {
                return None;
            }
            proto::InputEvent::Text { text }
        }
        InputEvent::ReleaseAll => proto::InputEvent::ReleaseAll,
    })
}

fn unit(v: f64) -> Option<f32> {
    v.is_finite().then(|| v.clamp(0.0, 1.0) as f32)
}

fn wheel(v: f64) -> Option<f32> {
    v.is_finite().then(|| v.clamp(-MAX_WHEEL_DELTA, MAX_WHEEL_DELTA) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn keys(v: &Value) -> Vec<String> {
        let mut k: Vec<String> = v.as_object().expect("object").keys().cloned().collect();
        k.sort();
        k
    }

    fn sorted(names: &[&str]) -> Vec<String> {
        let mut k: Vec<String> = names.iter().map(|s| s.to_string()).collect();
        k.sort();
        k
    }

    fn snapshot() -> SessionSnapshot {
        SessionSnapshot {
            id: "s-1".into(),
            role: Role::Viewer,
            peer_id: PeerId::new(482_113_907).unwrap(),
            peer_name: Some("Office iMac".into()),
            peer_os: None,
            state: CoreState::AwaitingAccept,
            reason: None,
            reason_code: None,
            attempts_left: None,
            peer_key: Some([0xAB; 32]),
            peer_fingerprint: Some("abcd 1234".into()),
            granted: Some(proto::Permissions::VIEW_ONLY),
            started_ms: 1_733_800_000_000,
        }
    }

    #[test]
    fn session_info_matches_contract() {
        let v = serde_json::to_value(SessionInfo::from(&snapshot())).unwrap();
        // contract.ts `SessionInfo`
        assert_eq!(
            keys(&v),
            sorted(&[
                "sessionId",
                "role",
                "peerId",
                "peerName",
                "peerOs",
                "state",
                "reason",
                "reasonCode",
                "attemptsLeft",
                "peerFingerprint",
                "granted",
                "startedMs"
            ])
        );
        assert_eq!(v["sessionId"], "s-1");
        assert_eq!(v["role"], "viewer");
        assert_eq!(v["peerId"], "482113907");
        assert_eq!(v["peerName"], "Office iMac");
        assert_eq!(v["peerOs"], Value::Null);
        assert_eq!(v["state"], "awaiting_accept");
        assert_eq!(v["reason"], Value::Null);
        assert_eq!(v["reasonCode"], Value::Null);
        assert_eq!(v["attemptsLeft"], Value::Null);
        assert_eq!(v["peerFingerprint"], "abcd 1234");
        // the raw key itself is never sent to the UI
        assert!(!v.to_string().contains("peerKey"));
        assert_eq!(
            v["granted"],
            json!({"view": true, "controlInput": false, "clipboard": false, "fileTransfer": false})
        );
        assert_eq!(v["startedMs"], 1_733_800_000_000u64);

        let mut host = snapshot();
        host.role = Role::Host;
        host.granted = None;
        host.state = CoreState::Failed;
        host.reason = Some("Declined".into());
        host.reason_code = Some(ReasonCode::DeclinedByMe);
        host.peer_fingerprint = None;
        let v = serde_json::to_value(SessionInfo::from(&host)).unwrap();
        assert_eq!(v["role"], "host");
        assert_eq!(v["state"], "failed");
        assert_eq!(v["granted"], Value::Null);
        assert_eq!(v["reason"], "Declined");
        assert_eq!(v["reasonCode"], "declined_by_me");
        assert_eq!(v["peerFingerprint"], Value::Null);
        assert_eq!(v["attemptsLeft"], Value::Null);

        // §5.2.1 password prompt: authenticating + wrong_password + attemptsLeft
        let mut auth = snapshot();
        auth.state = CoreState::Authenticating;
        auth.reason = Some("Wrong password. 2 attempts left.".into());
        auth.reason_code = Some(ReasonCode::WrongPassword);
        auth.attempts_left = Some(2);
        let v = serde_json::to_value(SessionInfo::from(&auth)).unwrap();
        assert_eq!(v["state"], "authenticating");
        assert_eq!(v["reasonCode"], "wrong_password");
        assert_eq!(v["attemptsLeft"], 2);
    }

    /// contract.ts without `/* */` and `//` comments.
    fn contract_ts() -> String {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../src/lib/bridge/contract.ts");
        let raw = std::fs::read_to_string(path).expect("contract.ts readable");
        let mut out = String::new();
        let mut rest = raw.as_str();
        while let Some(i) = rest.find("/*") {
            out.push_str(&rest[..i]);
            rest = rest[i..].find("*/").map_or("", |j| &rest[i + j + 2..]);
        }
        out.push_str(rest);
        out.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join("\n")
    }

    /// Top-level member names of `export interface <name> { ... }` in contract.ts.
    fn contract_interface_keys(name: &str) -> std::collections::BTreeSet<String> {
        let ts = contract_ts();
        let start = ts.find(&format!("export interface {name} {{")).unwrap_or_else(|| panic!("{name} in contract.ts"));
        let body = &ts[start..start + ts[start..].find("\n}").expect("interface ends")];
        body.lines()
            .filter(|l| l.starts_with("  ") && !l.starts_with("   "))
            .filter_map(|l| l.trim().split(':').next())
            .map(|k| k.trim_matches('"').trim_end_matches('?').to_string())
            .filter(|k| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
            .collect()
    }

    /// String literals of a TS union type `export type <name> = | "a" | "b";` in contract.ts.
    fn contract_union(name: &str) -> std::collections::BTreeSet<String> {
        let ts = contract_ts();
        let start = ts.find(&format!("export type {name} =")).unwrap_or_else(|| panic!("{name} in contract.ts"));
        let body = &ts[start..start + ts[start..].find(';').expect("union ends with ;")];
        let literals: std::collections::BTreeSet<String> = body
            .lines()
            .map(|l| l.split("//").next().unwrap_or(""))
            .flat_map(|l| l.split('"').skip(1).step_by(2).map(str::to_string).collect::<Vec<_>>())
            .collect();
        assert!(!literals.is_empty(), "no literals in {name}");
        literals
    }

    #[test]
    fn event_names_match_contract() {
        let ours: std::collections::BTreeSet<String> = [
            event::LOCAL_INFO,
            event::SESSION_UPDATED,
            event::SESSION_DISPLAYS,
            event::SESSION_STATS,
            event::SESSION_CHAT,
            event::SESSION_CLIPBOARD,
            event::INCOMING_REQUEST,
            event::INCOMING_CANCELLED,
            event::AUTH_FAILED,
            event::MENU_COMMAND,
            event::OPEN_CHAT,
            event::FILE_TRANSFER,
            event::OPEN_FILES,
            event::UPDATE_STATUS,
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(ours, contract_interface_keys("Events"));
    }

    #[test]
    fn registered_commands_match_contract() {
        let lib = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs")).unwrap();
        let start = lib.find("generate_handler![").expect("generate_handler in lib.rs");
        let list = &lib[start..start + lib[start..].find(']').unwrap()];
        let registered: std::collections::BTreeSet<String> = list
            .split(',')
            .filter_map(|item| item.trim().rsplit("commands::").next().filter(|_| item.contains("commands::")))
            .map(|name| name.trim().to_string())
            .collect();
        assert_eq!(registered, contract_interface_keys("Commands"));
    }

    #[test]
    fn reason_codes_match_contract_union() {
        // ReasonCode::as_str (kr-session) must produce exactly contract.ts's union.
        let mapped: std::collections::BTreeSet<String> =
            ReasonCode::ALL.iter().map(|c| c.as_str().to_string()).collect();
        assert_eq!(mapped.len(), ReasonCode::ALL.len(), "two codes map to the same literal");
        assert_eq!(mapped, contract_union("SessionReasonCode"));
    }

    #[test]
    fn languages_match_contract_union() {
        let ours: std::collections::BTreeSet<String> = [Language::Km, Language::En]
            .iter()
            .map(|l| serde_json::to_value(l).unwrap().as_str().unwrap().to_string())
            .collect();
        assert_eq!(ours, contract_union("Language"));
        assert_eq!(Language::default(), Language::Km);
        assert!(serde_json::from_value::<Language>(json!("fr")).is_err());
        assert!(serde_json::from_value::<Language>(json!("KM")).is_err());
    }

    #[test]
    fn session_states_use_contract_literals() {
        let all = [
            (CoreState::Connecting, "connecting"),
            (CoreState::Authenticating, "authenticating"),
            (CoreState::AwaitingAccept, "awaiting_accept"),
            (CoreState::Connected, "connected"),
            (CoreState::Closed, "closed"),
            (CoreState::Failed, "failed"),
        ];
        for (core, literal) in all {
            assert_eq!(serde_json::to_value(SessionState::from(core)).unwrap(), literal);
        }
        assert!(is_live(CoreState::Authenticating));
        assert!(!is_live(CoreState::Closed));
        assert!(!is_live(CoreState::Failed));
    }

    #[test]
    fn local_info_matches_contract() {
        let info = LocalInfo {
            id: None,
            status: NetworkStatus::from(&NetStatus::Connecting),
            display_name: "Lab PC".into(),
            os: "macOS 15.2".into(),
            app_version: "0.1.0".into(),
            server: "127.0.0.1:47800".into(),
            fingerprint: "abcd ef01".into(),
        };
        let v = serde_json::to_value(&info).unwrap();
        assert_eq!(keys(&v), sorted(&["id", "status", "displayName", "os", "appVersion", "server", "fingerprint"]));
        assert_eq!(v["id"], Value::Null);
        assert_eq!(v["status"], "connecting");
        let online = NetworkStatus::from(&NetStatus::Online(PeerId::new(123_456_789).unwrap()));
        assert_eq!(serde_json::to_value(online).unwrap(), "online");
        assert_eq!(serde_json::to_value(NetworkStatus::from(&NetStatus::Offline)).unwrap(), "offline");
    }

    #[test]
    fn settings_contact_recent_match_contract() {
        let s = Settings {
            display_name: "Studio".into(),
            server: "example.org".into(),
            unattended_password_set: true,
            always_ask: false,
            default_permissions: Permissions::default(),
            quality: Quality::Best,
            theme: ThemePref::Dark,
            language: Language::En,
            accept_incoming: true,
            usage_counts: false,
        };
        let v = serde_json::to_value(&s).unwrap();
        assert_eq!(
            keys(&v),
            sorted(&[
                "displayName",
                "server",
                "unattendedPasswordSet",
                "alwaysAsk",
                "defaultPermissions",
                "quality",
                "theme",
                "language",
                "acceptIncoming",
                "usageCounts"
            ])
        );
        assert_eq!(v["quality"], "best");
        assert_eq!(v["theme"], "dark");
        assert_eq!(v["language"], "en");
        assert_eq!(keys(&v["defaultPermissions"]), sorted(&["view", "controlInput", "clipboard", "fileTransfer"]));
        // Round trip as the UI sends it back.
        let back: Settings = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(back, s);
        // Only "km" / "en" are accepted from the UI.
        let mut bad = v;
        bad["language"] = json!("fr");
        assert!(serde_json::from_value::<Settings>(bad).is_err());

        let c = Contact {
            peer_id: "123456789".into(),
            alias: "Office".into(),
            tags: vec!["Work".into()],
            favorite: true,
            last_connected_ms: None,
        };
        let v = serde_json::to_value(&c).unwrap();
        assert_eq!(keys(&v), sorted(&["peerId", "alias", "tags", "favorite", "lastConnectedMs"]));

        let r = RecentSession {
            peer_id: "123456789".into(),
            peer_name: None,
            os: Some("Windows 11".into()),
            last_connected_ms: 5,
            thumbnail: None,
        };
        let v = serde_json::to_value(&r).unwrap();
        assert_eq!(keys(&v), sorted(&["peerId", "peerName", "os", "lastConnectedMs", "thumbnail"]));
    }

    #[test]
    fn event_payloads_match_contract() {
        let displays = SessionDisplays {
            session_id: "s".into(),
            displays: vec![DisplayInfo::from(&proto::DisplayInfo {
                index: 1,
                name: "Built-in".into(),
                width: 3024,
                height: 1964,
                scale_milli: 2000,
                primary: true,
            })],
            active: 1,
        };
        let v = serde_json::to_value(&displays).unwrap();
        assert_eq!(keys(&v), sorted(&["sessionId", "displays", "active"]));
        assert_eq!(keys(&v["displays"][0]), sorted(&["index", "name", "width", "height", "scale", "primary"]));
        assert_eq!(v["displays"][0]["scale"], 2.0);

        let stats = SessionStats { session_id: "s".into(), fps: 29.5, kbps: 1200.0, latency_ms: Some(18) };
        let v = serde_json::to_value(&stats).unwrap();
        assert_eq!(keys(&v), sorted(&["sessionId", "fps", "kbps", "latencyMs"]));
        assert_eq!(v["fps"], 29.5);

        let chat = ChatMessage { session_id: "s".into(), from: ChatFrom::Me, text: "hi".into(), ts: 9 };
        let v = serde_json::to_value(&chat).unwrap();
        assert_eq!(keys(&v), sorted(&["sessionId", "from", "text", "ts"]));
        assert_eq!(v["from"], "me");
        assert_eq!(serde_json::to_value(ChatFrom::Peer).unwrap(), "peer");

        let req = IncomingRequest {
            request_id: "r".into(),
            peer_id: "123456789".into(),
            peer_name: "Bopha".into(),
            peer_os: "macOS 14.6".into(),
            requested: Permissions::default(),
            expires_ms: 1_733_800_035_000,
        };
        let v = serde_json::to_value(&req).unwrap();
        assert_eq!(keys(&v), sorted(&["requestId", "peerId", "peerName", "peerOs", "requested", "expiresMs"]));
        assert_eq!(v["expiresMs"], 1_733_800_035_000u64);

        let failed = AuthFailed {
            peer_id: PeerId::new(205_667_341).unwrap().to_string(),
            peer_name: None,
            failures: 3,
            locked_until_ms: Some(1_733_800_060_000),
        };
        let v = serde_json::to_value(&failed).unwrap();
        assert_eq!(keys(&v), sorted(&["peerId", "peerName", "failures", "lockedUntilMs"]));
        assert_eq!(v["peerId"], "205667341");
        assert_eq!(v["peerName"], Value::Null);
        assert_eq!(v["failures"], 3);
        assert_eq!(v["lockedUntilMs"], 1_733_800_060_000u64);
        let v =
            serde_json::to_value(AuthFailed { locked_until_ms: None, peer_name: Some("x".into()), ..failed }).unwrap();
        assert_eq!(v["lockedUntilMs"], Value::Null);
        assert_eq!(v["peerName"], "x");

        let v = serde_json::to_value(SessionClipboard { session_id: "s".into(), text: "t".into() }).unwrap();
        assert_eq!(keys(&v), sorted(&["sessionId", "text"]));
        let v = serde_json::to_value(IncomingCancelled { request_id: "r".into() }).unwrap();
        assert_eq!(keys(&v), sorted(&["requestId"]));
    }

    fn transfer() -> TransferInfo {
        TransferInfo {
            session_id: "s-1".into(),
            transfer_id: 3,
            direction: kr_session::TransferDirection::Receive,
            name: "report.pdf".into(),
            size: 5_000_000_000,
            transferred: 5_000_000_000,
            state: kr_session::TransferState::Done,
            reason: None,
            saved_path: Some(["Users", "dara", "Downloads", "report (1).pdf"].iter().collect()),
        }
    }

    #[test]
    fn file_transfer_matches_contract() {
        let v = serde_json::to_value(FileTransfer::from(&transfer())).unwrap();
        let ours: std::collections::BTreeSet<String> = keys(&v).into_iter().collect();
        assert_eq!(ours, contract_interface_keys("FileTransfer"));
        assert_eq!(v["sessionId"], "s-1");
        assert_eq!(v["transferId"], 3);
        assert_eq!(v["direction"], "receive");
        assert_eq!(v["name"], "report.pdf");
        assert_eq!(v["size"], 5_000_000_000u64);
        assert_eq!(v["transferred"], 5_000_000_000u64);
        assert_eq!(v["state"], "done");
        assert_eq!(v["reasonCode"], Value::Null);
        // the saved name only: the folder never reaches the UI
        assert_eq!(v["savedName"], "report (1).pdf");
        assert!(!v.to_string().contains("dara"), "{v}");

        let failed = TransferInfo {
            direction: kr_session::TransferDirection::Send,
            state: kr_session::TransferState::Failed,
            reason: Some(kr_session::TransferReason::Folder),
            transferred: 0,
            saved_path: None,
            ..transfer()
        };
        let v = serde_json::to_value(FileTransfer::from(&failed)).unwrap();
        assert_eq!(v["direction"], "send");
        assert_eq!(v["state"], "failed");
        assert_eq!(v["reasonCode"], "folder");
        assert_eq!(v["savedName"], Value::Null);
    }

    #[test]
    fn transfer_literals_match_contract_unions() {
        use kr_session::{TransferDirection as D, TransferReason, TransferState as S};
        let literal = |v: Value| v.as_str().unwrap().to_string();
        let directions: std::collections::BTreeSet<String> = [D::Send, D::Receive]
            .into_iter()
            .map(|d| literal(serde_json::to_value(TransferDirection::from(d)).unwrap()))
            .collect();
        assert_eq!(directions, contract_union("TransferDirection"));
        let states: std::collections::BTreeSet<String> = [S::Waiting, S::Active, S::Done, S::Failed, S::Cancelled]
            .into_iter()
            .map(|s| literal(serde_json::to_value(TransferState::from(s)).unwrap()))
            .collect();
        assert_eq!(states, contract_union("TransferState"));
        let reasons: std::collections::BTreeSet<String> =
            TransferReason::ALL.iter().map(|r| r.as_str().to_string()).collect();
        assert_eq!(reasons.len(), TransferReason::ALL.len());
        assert_eq!(reasons, contract_union("TransferReasonCode"));
    }

    #[test]
    fn notification_labels_and_open_files_match_contract() {
        let labels: NotificationLabels = serde_json::from_value(json!({"fileReceived": "បានទទួល {file}"})).unwrap();
        assert_eq!(labels.file_received, "បានទទួល {file}");
        let v = serde_json::to_value(&labels).unwrap();
        let ours: std::collections::BTreeSet<String> = keys(&v).into_iter().collect();
        assert_eq!(ours, contract_interface_keys("NotificationLabels"));
        assert!(serde_json::from_value::<NotificationLabels>(json!({})).is_err());

        let v = serde_json::to_value(OpenFiles { session_id: "s".into() }).unwrap();
        assert_eq!(keys(&v), sorted(&["sessionId"]));
    }

    #[test]
    fn usage_preview_and_settings_match_contract() {
        let preview = UsagePreview {
            sends: true,
            destination: Some("https://dash.lab.koompi.com/api/public/remote/usage".into()),
            report: Some("{}".into()),
            today: None,
        };
        let v = serde_json::to_value(&preview).unwrap();
        let ours: std::collections::BTreeSet<String> = keys(&v).into_iter().collect();
        assert_eq!(ours, contract_interface_keys("UsagePreview"));
        assert_eq!(v["today"], Value::Null);
        let settings = crate::settings::StoredSettings::default().to_ui();
        let ours: std::collections::BTreeSet<String> =
            keys(&serde_json::to_value(&settings).unwrap()).into_iter().collect();
        assert_eq!(ours, contract_interface_keys("Settings"));
    }

    #[test]
    fn problem_report_shapes_match_contract() {
        let draft: ProblemDraft = serde_json::from_value(json!({
            "what": "The screen stays black.",
            "contact": "Telegram @example",
            "includeRemoteId": true,
            "lastErrors": [{"atMs": 1_765_530_480_000u64, "text": "Couldn't connect: The remote device is offline."}]
        }))
        .unwrap();
        assert!(draft.include_remote_id);
        assert_eq!(draft.last_errors[0].at_ms, 1_765_530_480_000);
        let ours: std::collections::BTreeSet<String> =
            keys(&serde_json::to_value(&draft).unwrap()).into_iter().collect();
        assert_eq!(ours, contract_interface_keys("ProblemDraft"));
        let ours: std::collections::BTreeSet<String> =
            keys(&serde_json::to_value(&draft.last_errors[0]).unwrap()).into_iter().collect();
        assert_eq!(ours, contract_interface_keys("ShownError"));
        // Only `what` is required.
        let bare: ProblemDraft = serde_json::from_value(json!({"what": "x"})).unwrap();
        assert!(!bare.include_remote_id && bare.contact.is_empty() && bare.last_errors.is_empty());

        let preview = ProblemPreview { report: "{}".into(), sends: false, destination: None, waiting: 2 };
        let v = serde_json::to_value(&preview).unwrap();
        let ours: std::collections::BTreeSet<String> = keys(&v).into_iter().collect();
        assert_eq!(ours, contract_interface_keys("ProblemPreview"));
        assert_eq!(v["destination"], Value::Null);

        let results: std::collections::BTreeSet<String> = [ProblemSendResult::Sent, ProblemSendResult::Queued]
            .iter()
            .map(|r| serde_json::to_value(r).unwrap().as_str().unwrap().to_string())
            .collect();
        assert_eq!(results, contract_union("ProblemSendResult"));
    }

    #[test]
    fn update_status_matches_contract() {
        let status = UpdateStatus {
            state: UpdateState::Downloading,
            current_version: "0.1.5".into(),
            version: Some("0.1.6".into()),
            downloaded: 4_096,
            total: Some(9_627_904),
            error_code: None,
            checked_at: Some(1_765_440_000_000),
        };
        let v = serde_json::to_value(&status).unwrap();
        let ours: std::collections::BTreeSet<String> = keys(&v).into_iter().collect();
        assert_eq!(ours, contract_interface_keys("UpdateStatus"));
        assert_eq!(v["state"], "downloading");
        assert_eq!(v["currentVersion"], "0.1.5");
        assert_eq!(v["version"], "0.1.6");
        assert_eq!(v["downloaded"], 4_096);
        assert_eq!(v["total"], 9_627_904);
        assert_eq!(v["errorCode"], Value::Null);
        assert_eq!(v["checkedAt"], 1_765_440_000_000u64);

        let failed = UpdateStatus {
            state: UpdateState::Error,
            version: None,
            downloaded: 0,
            total: None,
            error_code: Some(UpdateErrorCode::BadSignature),
            checked_at: None,
            ..status
        };
        let v = serde_json::to_value(&failed).unwrap();
        assert_eq!(v["state"], "error");
        assert_eq!(v["errorCode"], "bad_signature");
        assert_eq!(v["version"], Value::Null);
        assert_eq!(v["total"], Value::Null);
        assert_eq!(v["checkedAt"], Value::Null);
    }

    #[test]
    fn update_literals_match_contract_unions() {
        let literal = |v: Value| v.as_str().unwrap().to_string();
        let states: std::collections::BTreeSet<String> =
            UpdateState::ALL.iter().map(|s| literal(serde_json::to_value(s).unwrap())).collect();
        assert_eq!(states.len(), UpdateState::ALL.len());
        assert_eq!(states, contract_union("UpdateState"));
        let codes: std::collections::BTreeSet<String> =
            UpdateErrorCode::ALL.iter().map(|c| literal(serde_json::to_value(c).unwrap())).collect();
        assert_eq!(codes.len(), UpdateErrorCode::ALL.len());
        assert_eq!(codes, contract_union("UpdateErrorCode"));
        // the rejection text of install_update is the same literal
        for code in UpdateErrorCode::ALL {
            assert_eq!(literal(serde_json::to_value(code).unwrap()), code.as_str());
        }
    }

    #[test]
    fn new_installs_allow_file_transfer() {
        assert!(Permissions::default().file_transfer);
        assert_eq!(proto::Permissions::from(Permissions::default()), proto::Permissions::FULL);
    }

    #[test]
    fn permissions_and_quality_roundtrip() {
        let p: Permissions = serde_json::from_value(
            json!({"view": true, "controlInput": false, "clipboard": true, "fileTransfer": false}),
        )
        .unwrap();
        let core: proto::Permissions = p.into();
        assert_eq!(
            core,
            proto::Permissions { view: true, control_input: false, clipboard: true, file_transfer: false }
        );
        assert_eq!(Permissions::from(core), p);
        for q in [Quality::Speed, Quality::Balanced, Quality::Best] {
            assert_eq!(Quality::from(proto::Quality::from(q)), q);
        }
        let q: Quality = serde_json::from_value(json!("speed")).unwrap();
        assert_eq!(q, Quality::Speed);
    }

    #[test]
    fn peer_id_parsing() {
        assert_eq!(parse_peer_id("123456789").unwrap().to_string(), "123456789");
        assert_eq!(parse_peer_id("123 456 789").unwrap().to_string(), "123456789");
        assert_eq!(parse_peer_id(" 123-456-789 ").unwrap().to_string(), "123456789");
        for bad in ["", "12345678", "1234567890", "012345678", "12345678a", "abc"] {
            assert!(parse_peer_id(bad).is_err(), "{bad:?} should be rejected");
        }
        assert_eq!(canonical_peer_id("123 456 789"), "123456789");
        assert_eq!(canonical_peer_id(" junk "), "junk");
    }

    fn batch(v: Value) -> Vec<proto::InputEvent> {
        to_proto_events(serde_json::from_value(v).expect("valid batch"))
    }

    #[test]
    fn input_all_variants() {
        let out = batch(json!([
            {"type": "mouseMove", "x": 0.25, "y": 0.75},
            {"type": "mouseButton", "button": "left", "down": true, "x": 0.5, "y": 0.5},
            {"type": "mouseButton", "button": "right", "down": false, "x": 0, "y": 1},
            {"type": "mouseButton", "button": "middle", "down": true, "x": 0.1, "y": 0.1},
            {"type": "mouseButton", "button": "back", "down": true, "x": 0.1, "y": 0.1},
            {"type": "mouseButton", "button": "forward", "down": true, "x": 0.1, "y": 0.1},
            {"type": "wheel", "dx": 0, "dy": -48.5},
            {"type": "key", "code": "KeyA", "down": true},
            {"type": "text", "text": "សួស្តី"},
            {"type": "releaseAll"}
        ]));
        use proto::InputEvent as P;
        use proto::MouseButton as B;
        assert_eq!(
            out,
            vec![
                P::MouseMove { x: 0.25, y: 0.75 },
                P::MouseButton { button: B::Left, down: true, x: 0.5, y: 0.5 },
                P::MouseButton { button: B::Right, down: false, x: 0.0, y: 1.0 },
                P::MouseButton { button: B::Middle, down: true, x: 0.1, y: 0.1 },
                P::MouseButton { button: B::Back, down: true, x: 0.1, y: 0.1 },
                P::MouseButton { button: B::Forward, down: true, x: 0.1, y: 0.1 },
                P::Wheel { dx: 0.0, dy: -48.5 },
                P::Key { code: "KeyA".into(), down: true },
                P::Text { text: "សួស្តី".into() },
                P::ReleaseAll,
            ]
        );
    }

    #[test]
    fn input_clamps_and_drops() {
        let out = batch(json!([
            {"type": "mouseMove", "x": -0.2, "y": 1.7},
            {"type": "mouseButton", "button": "left", "down": false, "x": 2, "y": -1},
            {"type": "mouseMove", "x": null, "y": 0.5},
            {"type": "mouseButton", "button": "left", "down": true, "x": 0.5, "y": null},
            {"type": "wheel", "dx": 1e9, "dy": -1e9},
            {"type": "wheel", "dx": null, "dy": 3},
            {"type": "key", "code": "", "down": true},
            {"type": "text", "text": ""}
        ]));
        use proto::InputEvent as P;
        assert_eq!(
            out,
            vec![
                P::MouseMove { x: 0.0, y: 1.0 },
                P::MouseButton { button: proto::MouseButton::Left, down: false, x: 1.0, y: 0.0 },
                P::Wheel { dx: MAX_WHEEL_DELTA as f32, dy: -MAX_WHEEL_DELTA as f32 },
            ]
        );
    }

    #[test]
    fn input_rejects_unknown_shapes() {
        assert!(serde_json::from_value::<Vec<InputEvent>>(json!([{"type": "pinch", "scale": 2}])).is_err());
        assert!(
            serde_json::from_value::<Vec<InputEvent>>(
                json!([{"type": "mouseButton", "button": "side", "down": true, "x": 0, "y": 0}])
            )
            .is_err()
        );
        assert!(serde_json::from_value::<Vec<InputEvent>>(json!([{"x": 0, "y": 0}])).is_err());
    }
}
