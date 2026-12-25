//! KOOMPI Remote session layer: one [`Service`] per device that owns the
//! rendezvous connection, accepts incoming (host) sessions and runs outgoing
//! (viewer) sessions on top of kr-net / kr-media / kr-input.
//!
//! **Contract status:** the public API in this file was fixed by the lead
//! (docs/ARCHITECTURE.md §4.5) so the desktop app and this crate can be built
//! in parallel. Implementation details are free; *adding* public items is fine;
//! changing or removing the items below needs the lead's sign-off.
//!
//! # Usage
//!
//! ```no_run
//! # async fn demo() -> kr_session::Result<()> {
//! use std::sync::Arc;
//! use kr_session::*;
//!
//! let data = default_data_dir(std::env::var("KR_PROFILE").ok().as_deref());
//! let identity = Arc::new(Identity::load_or_create(&data.join("identity.key"))?);
//! let local = PeerInfo { display_name: "My Mac".into(), os: "macOS 15".into(), app_version: "0.1.0".into() };
//! let downloads = std::env::current_dir()?;
//! let host = HostPolicy::default();
//! let cfg = ServiceConfig { server: "127.0.0.1:47800".into(), identity, local, host, downloads };
//! let (service, mut events) = Service::start(cfg, Backends::system()?);
//! while let Some(ev) = events.recv().await {
//!     match ev {
//!         ServiceEvent::IncomingRequest { request_id, .. } => service.respond_incoming(&request_id, true, None)?,
//!         other => println!("{other:?}"),
//!     }
//! }
//! # Ok(()) }
//! ```
//!
//! # Threading and ordering
//!
//! * Every [`Service`] method is synchronous and non-blocking (no I/O, no
//!   awaiting); call them from any thread, e.g. straight from Tauri commands.
//!   Work happens on Tokio tasks spawned by [`Service::start`].
//! * All [`ServiceEvent`]s of one service go through a single unbounded
//!   channel in the order they happened. A session's `SessionUpdated` events
//!   are emitted under the registry lock, so their order matches the order of
//!   state changes, and the snapshot returned by [`Service::connect`] has
//!   already been emitted as `SessionUpdated` when `connect` returns.
//! * A host prompt is announced as `SessionUpdated { role: Host, state:
//!   AwaitingAccept }` followed by `IncomingRequest`. The request id is the host
//!   session id.
//! * [`VideoSink`]s run on the session's Tokio task: keep them short (copy the
//!   bytes into a channel). The frame is acknowledged once the sink returns,
//!   which is what paces the host (≤ 2 frames in flight).
//!
//! # Security
//!
//! * **Key pinning:** pass the key from [`SessionSnapshot::peer_key`] back as
//!   [`ConnectOptions::expected_key`]; a different key fails with
//!   [`ReasonCode::IdentityChanged`] before anything is sent.
//! * **Passwords:** wrong guesses are counted per viewer key across sessions
//!   and globally ([`Tuning::auth_lockouts`]); while locked, passwords are
//!   refused without running argon2. Every wrong guess emits
//!   [`ServiceEvent::AuthFailed`].
//! * **Host slots:** at most 2 unauthenticated sessions per viewer key, 8 in
//!   total and 16 connected; other offers are dropped.
//! * **Input kill switch:** [`InputBackend::cancel_pending`] runs when control
//!   is revoked, a controlling session ends and on [`Service::shutdown`]; a
//!   viewer that overflows the injection queue is disconnected.
//! * **Peer data:** 64 KiB message limit until accepted; names and display
//!   lists are sanitised and capped; chat is capped at [`MAX_CHAT_CHARS`];
//!   video frames are validated before they reach the [`VideoSink`]; grants
//!   never exceed what the viewer requested; per-session send queues are
//!   bounded and pings / display switches rate-limited.
//! * **File transfer** (ARCHITECTURE §3.1): only while `file_transfer` is
//!   granted; offered names are cleaned (no paths, device names, control or
//!   bidi characters), sizes, chunk offsets, the 512 KiB window, the number
//!   of incoming files and the offer rate are checked, and data goes to a
//!   `*.part` file that is renamed to a free name only when complete.
//!   Received files are never opened or run.
//!
//! # File transfer
//!
//! [`Service::send_files`] queues files for the peer (one at a time per
//! session and direction), [`Service::cancel_transfer`] stops one, and every
//! change is reported as [`ServiceEvent::Transfer`] (creation, state changes,
//! progress at most every 250 ms). Files the peer sends are saved in
//! [`ServiceConfig::downloads`]; [`Service::received_file`] gives the saved
//! path of a finished one. The last 100 finished transfers of a session are
//! kept (as long as the session itself is listed by [`Service::sessions`]).

#![warn(missing_docs)]

mod backends;
mod guard;
mod host;
mod os;
mod packet;
mod password;
mod paths;
mod service;
mod session;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod system;
mod throttle;
mod transfer;
mod viewer;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use futures::future::BoxFuture;
use tokio::sync::mpsc;

pub use kr_net::{Identity, NetError, NetStatus, RendezvousConfig, fingerprint_of};
pub use kr_proto::PeerId;
pub use kr_proto::session::{
    ClipboardData, DisplayInfo, InputEvent, PeerInfo, Permissions, Quality, VideoFrame,
};
// Types that appear inside the re-exported ones (handy for callers and tests).
pub use kr_proto::session::{FrameRect, MouseButton, VideoCodec};

pub use backends::{NullClipboard, NullInput, NullScreen};
pub use os::os_description;
pub use packet::{PACKET_HEADER_LEN, PACKET_MAGIC, PACKET_VERSION};
pub use password::verify_password;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub use system::{SystemClipboard, SystemInput, SystemScreen};

// ------------------------------------------------------------------ errors

/// Errors returned by [`Service`] methods and backends.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SessionError {
    /// No session (or pending incoming request, or transfer) with this id.
    #[error("no such session: {0}")]
    NotFound(String),
    /// The call does not fit the session's role or state (e.g. input on a
    /// session that is not connected yet).
    #[error("not possible in the current state: {0}")]
    InvalidState(String),
    /// `connect` was given this device's own ID.
    #[error("you can't connect to your own device")]
    SelfConnect,
    /// `connect` while the rendezvous connection is not online.
    #[error("not connected to the server")]
    Offline,
    /// Networking error from kr-net.
    #[error(transparent)]
    Net(#[from] NetError),
    /// Screen capture failed (permission, display gone, ...).
    #[error("screen capture: {0}")]
    Media(String),
    /// Windows shows a screen programs cannot capture (a UAC prompt, the lock
    /// screen). It passes: the session waits instead of ending.
    #[error("Windows is showing a protected screen")]
    ScreenBlocked,
    /// Input injection failed.
    #[error("input: {0}")]
    Input(String),
    /// Password hashing failed (or an empty password was given).
    #[error("password: {0}")]
    Password(String),
    /// File-system error.
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
}

/// `Result` with [`SessionError`] as the default error.
pub type Result<T, E = SessionError> = std::result::Result<T, E>;

// ------------------------------------------------------------------ config

/// How this device answers incoming sessions.
#[derive(Debug, Clone, PartialEq)]
pub struct HostPolicy {
    /// `false` ⇒ every incoming session is rejected (`RejectReason::HostBusy`).
    pub accept_incoming: bool,
    /// argon2id PHC string from [`hash_password`]; `None` ⇒ no unattended access.
    pub password_hash: Option<String>,
    /// Ask the local user even when the viewer supplied the right password.
    pub always_ask: bool,
    /// Granted on password-accept; pre-selected in the accept prompt.
    pub default_permissions: Permissions,
    /// Initial stream quality for incoming sessions.
    pub default_quality: Quality,
}

impl Default for HostPolicy {
    fn default() -> Self {
        Self {
            accept_incoming: true,
            password_hash: None,
            always_ask: false,
            default_permissions: Permissions::FULL,
            default_quality: Quality::Balanced,
        }
    }
}

/// Everything [`Service::start`] needs.
pub struct ServiceConfig {
    /// "host" or "host:port" (default port 47800).
    pub server: String,
    /// This device's long-term identity (see [`Identity::load_or_create`]).
    pub identity: Arc<Identity>,
    /// Name / OS / version sent to peers in the session hello.
    pub local: PeerInfo,
    /// How incoming sessions are answered. Changeable with [`Service::set_host_policy`].
    pub host: HostPolicy,
    /// Where files received from peers are saved (created when the first
    /// file arrives). The desktop app passes the user's Downloads folder.
    pub downloads: PathBuf,
}

/// Longest chat message, in chars, in either direction (longer ones are cut).
pub const MAX_CHAT_CHARS: usize = 2000;

/// Wrong unattended-access passwords a host accepts from one viewer key (across
/// sessions) before it answers `TooManyAttempts`, hangs up and locks the key
/// (see [`Tuning::auth_lockouts`]). The viewer counts down from it per session.
pub const MAX_PASSWORD_ATTEMPTS: u32 = 3;

/// Timing knobs of a [`Service`]. [`Default`] gives the production values
/// (ARCHITECTURE §3 / §5.2.1); tests shorten them via [`Service::start_with`].
#[derive(Debug, Clone)]
pub struct Tuning {
    /// Host: how long the local user has to answer an accept prompt before
    /// the viewer gets `Rejected{Timeout}` (default 35 s; the UI answers
    /// "no" itself after 30 s).
    pub incoming_timeout: Duration,
    /// Host: total time a viewer has to authenticate (hello → accepted or
    /// prompt), covering password retries (default 120 s).
    pub auth_timeout: Duration,
    /// Both: how long to wait for the peer's hello after the secure channel
    /// is up (default 20 s).
    pub handshake_timeout: Duration,
    /// Viewer: give up waiting for the host's answer to `AuthRequest`
    /// (default 60 s, longer than the host's own prompt timeout).
    pub answer_timeout: Duration,
    /// Both: session-level `Ping` period (default 5 s).
    pub ping_interval: Duration,
    /// Both: a session with no message from the peer for this long is marked
    /// `Failed` (default 20 s).
    pub dead_after: Duration,
    /// Both: `ServiceEvent::Stats` period while connected (default 1 s).
    pub stats_interval: Duration,
    /// Host: unacknowledged video frames allowed in flight (default 2).
    pub max_frames_in_flight: usize,
    /// Ended sessions kept in [`Service::sessions`] until dismissed with
    /// [`Service::disconnect`] (oldest dropped first; default 16).
    pub max_ended_sessions: usize,
    /// Host: lock durations for a viewer key after every
    /// [`MAX_PASSWORD_ATTEMPTS`] wrong passwords, one per consecutive lock;
    /// the last one repeats (default 1 min, 5 min, 15 min, 1 h). Counted per
    /// viewer key across sessions; reset by a correct password.
    pub auth_lockouts: Vec<Duration>,
    /// Host: more than [`Self::auth_global_max_failures`] wrong passwords
    /// (from any keys) within this window pause password authentication for
    /// everyone for [`Self::auth_global_pause`] (default 10 min). The accept
    /// prompt keeps working.
    pub auth_global_window: Duration,
    /// See [`Self::auth_global_window`] (default 10).
    pub auth_global_max_failures: u32,
    /// See [`Self::auth_global_window`] (default 5 min).
    pub auth_global_pause: Duration,
    /// Rendezvous client timings (reconnect back-off etc.).
    pub rendezvous: RendezvousConfig,
    /// File transfer: bytes per `FileChunk` this device sends (default
    /// 64 KiB; clamped to 1 B ..= 256 KiB, the protocol maximum).
    pub file_chunk_size: usize,
    /// File transfer: bytes this device keeps unacknowledged per transfer
    /// (default 512 KiB, the protocol maximum; at least one chunk and at
    /// most 16 chunks, so the send queue never fills with file data).
    pub file_window: usize,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            incoming_timeout: Duration::from_secs(35),
            auth_timeout: Duration::from_secs(120),
            handshake_timeout: Duration::from_secs(20),
            answer_timeout: Duration::from_secs(60),
            ping_interval: Duration::from_secs(5),
            dead_after: Duration::from_secs(20),
            stats_interval: Duration::from_secs(1),
            max_frames_in_flight: 2,
            max_ended_sessions: 16,
            auth_lockouts: vec![
                Duration::from_secs(60),
                Duration::from_secs(5 * 60),
                Duration::from_secs(15 * 60),
                Duration::from_secs(60 * 60),
            ],
            auth_global_window: Duration::from_secs(10 * 60),
            auth_global_max_failures: 10,
            auth_global_pause: Duration::from_secs(5 * 60),
            rendezvous: RendezvousConfig::default(),
            file_chunk_size: transfer::DEFAULT_CHUNK,
            file_window: transfer::MAX_WINDOW,
        }
    }
}

/// Hash an unattended-access password (argon2id, PHC string format).
///
/// Fails with [`SessionError::Password`] for an empty password. CPU-heavy
/// (~tens of ms): call it off the UI thread. Check passwords with
/// [`verify_password`].
pub fn hash_password(password: &str) -> Result<String> {
    password::hash(password)
}

/// Per-user data directory shared by the desktop app and kr-cli:
/// `<OS data dir>/org.koompi.remote` or `.../org.koompi.remote/profiles/<profile>`.
/// `profile` normally comes from the `KR_PROFILE` env var.
///
/// `<OS data dir>` is `~/Library/Application Support` (macOS),
/// `$XDG_DATA_HOME` or `~/.local/share` (Linux), `%APPDATA%` (Windows).
/// Empty profiles mean "no profile"; characters other than ASCII letters,
/// digits, `-` and `_` are replaced by `_`. The directory is not created.
pub fn default_data_dir(profile: Option<&str>) -> PathBuf {
    paths::data_dir(profile)
}

// ------------------------------------------------------------------ backends (injectable for tests)

/// Screen capture used by host sessions. [`Backends::system`] wraps kr-media.
pub trait ScreenBackend: Send + Sync + 'static {
    /// Displays in kr-media order (index 0 = primary).
    fn displays(&self) -> Result<Vec<DisplayInfo>>;
    /// Start streaming `display`. Errors (e.g. Screen Recording permission
    /// denied) fail only the host session that asked, with the error text as
    /// the session's reason.
    fn start(&self, display: u32, quality: Quality) -> Result<Box<dyn FrameStream>>;
}

/// A running capture stream (pull model, see kr-media `VideoStream`).
/// Dropping it stops the capture.
pub trait FrameStream: Send + 'static {
    /// Next frame (the first one, and the first after a keyframe request,
    /// quality or display switch, must be a keyframe).
    ///
    /// * `Ok(Some(frame))` — a frame.
    /// * `Ok(None)` — the stream has ended for good; the session fails.
    /// * `Err(_)` — transient error; the session retries after a short pause
    ///   and fails only if errors persist for 10 s.
    ///
    /// **Must be cancel-safe**: the session drops the future whenever another
    /// event (ack, control message) arrives first, and calls again.
    fn next_frame(&mut self) -> BoxFuture<'_, Result<Option<VideoFrame>>>;
    /// Make the next frame a keyframe.
    fn request_keyframe(&self);
    /// Switch the quality preset (next frame is a keyframe).
    fn set_quality(&self, quality: Quality);
    /// Switch display (next frame is a keyframe of it).
    fn select_display(&self, index: u32) -> Result<()>;
}

/// Input injection used by host sessions. [`Backends::system`] wraps kr-input.
pub trait InputBackend: Send + Sync + 'static {
    /// Inject one event on `display` (coordinates normalised to that display).
    /// Must not block.
    fn inject(&self, display: u32, event: InputEvent);
    /// Release every key and button still held (queued events are kept).
    fn release_all(&self);
    /// Like [`Self::inject`], but reports a full queue. Sessions use this one.
    /// The default queues with `inject` and never fails.
    fn try_inject(&self, display: u32, event: InputEvent) -> std::result::Result<(), InjectError> {
        self.inject(display, event);
        Ok(())
    }
    /// Kill switch: drop every queued event without injecting it, then
    /// release all held keys and buttons, immediately. Called when control is
    /// revoked, when a controlling session ends and on shutdown. Must not
    /// block. The default only calls [`Self::release_all`].
    fn cancel_pending(&self) {
        self.release_all();
    }
}

/// OS clipboard shared by all sessions. [`Backends::system`] wraps kr-input.
pub trait ClipboardBackend: Send + Sync + 'static {
    /// Local clipboard changes (each subscriber gets every change).
    fn subscribe(&self) -> tokio::sync::broadcast::Receiver<ClipboardData>;
    /// Apply peer data locally (must not echo back to subscribers). `Err`
    /// when the data is refused (too large, clipboard disabled...); sessions
    /// report `ServiceEvent::Clipboard` only on `Ok`.
    fn set(&self, data: ClipboardData) -> Result<()>;
}

/// The OS integrations a [`Service`] uses. Cheap to clone.
#[derive(Clone)]
pub struct Backends {
    /// Screen capture (host sessions).
    pub screen: Arc<dyn ScreenBackend>,
    /// Input injection (host sessions with `control_input`).
    pub input: Arc<dyn InputBackend>,
    /// Clipboard sync (sessions with `clipboard`).
    pub clipboard: Arc<dyn ClipboardBackend>,
}

impl Backends {
    /// Real capture / injection / clipboard for this OS.
    ///
    /// Nothing is opened eagerly: the input thread starts on the first
    /// injected event and clipboard polling on the first clipboard
    /// subscription, so a device that is never controlled never touches
    /// them. Currently always `Ok`; errors surface per session.
    ///
    /// Not available on iOS and Android, which only view.
    #[cfg(not(any(target_os = "ios", target_os = "android")))]
    pub fn system() -> Result<Self> {
        Ok(Self {
            screen: Arc::new(SystemScreen::new()),
            input: Arc::new(SystemInput::new()),
            clipboard: Arc::new(SystemClipboard::new()),
        })
    }

    /// No capture, no input, no clipboard: for view-only processes (and the
    /// CLI's safe defaults). Host sessions on such a device fail at start.
    pub fn none() -> Self {
        Self {
            screen: Arc::new(NullScreen),
            input: Arc::new(NullInput),
            clipboard: Arc::new(NullClipboard::new()),
        }
    }
}

// ------------------------------------------------------------------ sessions

/// Random hex id of a session (unique within a process).
pub type SessionId = String;
/// Id of a pending incoming request (currently equal to the host session id).
pub type RequestId = String;

/// Which side of a session this device is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// This device views / controls the peer.
    Viewer,
    /// This device is viewed / controlled by the peer.
    Host,
}

/// Session life cycle (matches the UI's `SessionState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionState {
    /// Rendezvous + relay + E2E handshake.
    Connecting,
    /// Viewer: password check pending or needed. See `SessionSnapshot::reason`.
    Authenticating,
    /// Waiting for the person at the host to accept.
    AwaitingAccept,
    /// Streaming.
    Connected,
    /// Ended normally (either side disconnected, request declined/withdrawn).
    Closed,
    /// Ended by an error, timeout or rejection. `reason` says why.
    Failed,
}

impl SessionState {
    /// `true` for `Closed` and `Failed`.
    pub fn is_ended(self) -> bool {
        matches!(self, SessionState::Closed | SessionState::Failed)
    }
}

/// Why a session is waiting, failed or ended. The UI translates these (English /
/// Khmer); never show `SessionSnapshot::reason` to end users.
/// Serialised by the app as snake_case strings (contract.ts `SessionReasonCode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum ReasonCode {
    // viewer: authentication
    /// Host requires a password and none was given.
    PasswordRequired,
    /// Wrong password; see `attempts_left`.
    WrongPassword,
    /// Too many wrong passwords (both roles).
    TooManyAttempts,
    /// The remote user clicked Decline.
    Declined,
    /// The remote user did not answer the accept prompt in time (both roles).
    AcceptTimeout,
    /// The host has incoming connections turned off (both roles).
    IncomingDisabled,
    // viewer: reaching the peer
    /// Target is not online.
    PeerOffline,
    /// No device with this ID.
    PeerNotFound,
    /// Tried to connect to ourselves.
    SelfConnect,
    /// Server rate limit.
    RateLimited,
    /// Server busy.
    ServerBusy,
    /// Not registered with / cannot reach the rendezvous server.
    ServerUnreachable,
    // both: channel / network
    /// The peer's identity key did not match (possible interception).
    IdentityMismatch,
    /// Viewer: the host's key differs from the one pinned on an earlier
    /// connection ([`ConnectOptions::expected_key`]); possible impersonation.
    /// Nothing was sent to the device.
    IdentityChanged,
    /// Viewer: we did not finish authenticating (password) in time.
    AuthTimeout,
    /// Secure channel / handshake setup timed out.
    HandshakeTimeout,
    /// Socket or protocol-level network failure.
    NetworkError,
    /// The connection dropped.
    ConnectionLost,
    /// The peer stopped answering (no traffic for the dead-peer timeout).
    TimedOut,
    /// The peer violated the protocol.
    ProtocolError,
    // endings
    /// We ended it (viewer: Disconnect; host: End session).
    EndedByMe,
    /// The other side ended it.
    EndedByPeer,
    // host side
    /// Host: the local user declined the request.
    DeclinedByMe,
    /// Host: the viewer withdrew the request while we were prompting.
    ViewerCancelled,
    /// Host: the viewer left before the session was established.
    ViewerLeft,
    /// Screen capture failed (e.g. Screen Recording permission): on the host,
    /// or reported by the host to the viewer.
    CaptureFailed,
    /// Anything else; `reason` has details.
    Other,
}

impl ReasonCode {
    /// Every code, in declaration order (e.g. for translation-completeness checks).
    pub const ALL: &'static [ReasonCode] = &[
        ReasonCode::PasswordRequired,
        ReasonCode::WrongPassword,
        ReasonCode::TooManyAttempts,
        ReasonCode::Declined,
        ReasonCode::AcceptTimeout,
        ReasonCode::IncomingDisabled,
        ReasonCode::PeerOffline,
        ReasonCode::PeerNotFound,
        ReasonCode::SelfConnect,
        ReasonCode::RateLimited,
        ReasonCode::ServerBusy,
        ReasonCode::ServerUnreachable,
        ReasonCode::IdentityMismatch,
        ReasonCode::IdentityChanged,
        ReasonCode::AuthTimeout,
        ReasonCode::HandshakeTimeout,
        ReasonCode::NetworkError,
        ReasonCode::ConnectionLost,
        ReasonCode::TimedOut,
        ReasonCode::ProtocolError,
        ReasonCode::EndedByMe,
        ReasonCode::EndedByPeer,
        ReasonCode::DeclinedByMe,
        ReasonCode::ViewerCancelled,
        ReasonCode::ViewerLeft,
        ReasonCode::CaptureFailed,
        ReasonCode::Other,
    ];

    /// The snake_case name used by the UI contract (`SessionReasonCode` in
    /// contract.ts), e.g. `"wrong_password"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            ReasonCode::PasswordRequired => "password_required",
            ReasonCode::WrongPassword => "wrong_password",
            ReasonCode::TooManyAttempts => "too_many_attempts",
            ReasonCode::Declined => "declined",
            ReasonCode::AcceptTimeout => "accept_timeout",
            ReasonCode::IncomingDisabled => "incoming_disabled",
            ReasonCode::PeerOffline => "peer_offline",
            ReasonCode::PeerNotFound => "peer_not_found",
            ReasonCode::SelfConnect => "self_connect",
            ReasonCode::RateLimited => "rate_limited",
            ReasonCode::ServerBusy => "server_busy",
            ReasonCode::ServerUnreachable => "server_unreachable",
            ReasonCode::IdentityMismatch => "identity_mismatch",
            ReasonCode::IdentityChanged => "identity_changed",
            ReasonCode::AuthTimeout => "auth_timeout",
            ReasonCode::HandshakeTimeout => "handshake_timeout",
            ReasonCode::NetworkError => "network_error",
            ReasonCode::ConnectionLost => "connection_lost",
            ReasonCode::TimedOut => "timed_out",
            ReasonCode::ProtocolError => "protocol_error",
            ReasonCode::EndedByMe => "ended_by_me",
            ReasonCode::EndedByPeer => "ended_by_peer",
            ReasonCode::DeclinedByMe => "declined_by_me",
            ReasonCode::ViewerCancelled => "viewer_cancelled",
            ReasonCode::ViewerLeft => "viewer_left",
            ReasonCode::CaptureFailed => "capture_failed",
            ReasonCode::Other => "other",
        }
    }
}

impl std::fmt::Display for ReasonCode {
    /// Same as [`ReasonCode::as_str`].
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Options for [`Service::connect_with`]. Build with struct update syntax:
/// `ConnectOptions { expected_key: Some(key), ..ConnectOptions::default() }`.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct ConnectOptions {
    /// Unattended-access password, sent only if the host checks passwords.
    pub password: Option<String>,
    /// The host's identity key pinned on an earlier connection
    /// ([`SessionSnapshot::peer_key`]). If the server reports another key the
    /// session fails with [`ReasonCode::IdentityChanged`] before the relay is
    /// dialled.
    pub expected_key: Option<[u8; 32]>,
    /// Permissions to ask for (default [`DEFAULT_REQUESTED`]). Whatever the
    /// host grants is intersected with this, including later
    /// `PermissionsChanged` updates.
    pub requested: Option<Permissions>,
}

impl std::fmt::Debug for ConnectOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConnectOptions")
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .field("expected_key", &self.expected_key.as_ref().map(fingerprint_of))
            .field("requested", &self.requested)
            .finish()
    }
}

/// What a viewer asks for unless [`ConnectOptions::requested`] says otherwise:
/// everything, file transfer included (ARCHITECTURE §3.1).
pub const DEFAULT_REQUESTED: Permissions = Permissions::FULL;

// ------------------------------------------------------------------ file transfer

/// Id of a transfer, unique within its session: the viewer's are odd, the
/// host's even (ARCHITECTURE §3.1).
pub type TransferId = u32;

/// Which way a file goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferDirection {
    /// This device sends the file.
    Send,
    /// This device receives the file.
    Receive,
}

/// Life cycle of a transfer (contract.ts `TransferState`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransferState {
    /// Queued behind another file, or offered and not accepted yet.
    Waiting,
    /// Bytes are moving.
    Active,
    /// Sent (the receiver confirmed it saved the file) / saved.
    Done,
    /// Stopped by an error or a refusal; see [`TransferInfo::reason`].
    Failed,
    /// Stopped by either user; see [`TransferInfo::reason`].
    Cancelled,
}

impl TransferState {
    /// `true` for `Done`, `Failed` and `Cancelled`.
    pub fn is_finished(self) -> bool {
        matches!(self, TransferState::Done | TransferState::Failed | TransferState::Cancelled)
    }
}

/// Why a transfer failed or was cancelled. The UI translates these;
/// serialised as snake_case strings (contract.ts `TransferReasonCode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TransferReason {
    /// This side cancelled it.
    Cancelled,
    /// The other side cancelled it.
    PeerCancelled,
    /// File transfer is not granted, or was turned off during the transfer.
    NotAllowed,
    /// The receiver already has its maximum of files coming in (or too many
    /// offers arrived within a minute).
    TooMany,
    /// A folder was given; only files can be sent.
    Folder,
    /// The file could not be read (sender).
    ReadFailed,
    /// The file could not be written, e.g. the disk is full (receiver).
    WriteFailed,
    /// The other side broke the rules (bad name, size or data).
    Invalid,
    /// The session ended before the transfer finished.
    ConnectionLost,
}

impl TransferReason {
    /// Every reason, in declaration order.
    pub const ALL: &'static [TransferReason] = &[
        TransferReason::Cancelled,
        TransferReason::PeerCancelled,
        TransferReason::NotAllowed,
        TransferReason::TooMany,
        TransferReason::Folder,
        TransferReason::ReadFailed,
        TransferReason::WriteFailed,
        TransferReason::Invalid,
        TransferReason::ConnectionLost,
    ];

    /// The snake_case name used by the UI contract, e.g. `"peer_cancelled"`.
    pub const fn as_str(self) -> &'static str {
        match self {
            TransferReason::Cancelled => "cancelled",
            TransferReason::PeerCancelled => "peer_cancelled",
            TransferReason::NotAllowed => "not_allowed",
            TransferReason::TooMany => "too_many",
            TransferReason::Folder => "folder",
            TransferReason::ReadFailed => "read_failed",
            TransferReason::WriteFailed => "write_failed",
            TransferReason::Invalid => "invalid",
            TransferReason::ConnectionLost => "connection_lost",
        }
    }
}

impl std::fmt::Display for TransferReason {
    /// Same as [`TransferReason::as_str`].
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One file going either way. Always the full snapshot (contract.ts
/// `FileTransfer`, except that the UI gets only the file name of
/// `saved_path`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransferInfo {
    /// The session it belongs to.
    pub session_id: SessionId,
    /// Unique within the session (viewer odd, host even).
    pub transfer_id: TransferId,
    /// Send or receive.
    pub direction: TransferDirection,
    /// File name only, never a path; cleaned for display and saving (a
    /// received file may be saved under a numbered variant, see `saved_path`).
    pub name: String,
    /// Bytes.
    pub size: u64,
    /// Send: bytes the receiver confirmed; receive: bytes written.
    pub transferred: u64,
    /// Current state.
    pub state: TransferState,
    /// Set when `state` is `Failed` or `Cancelled`.
    pub reason: Option<TransferReason>,
    /// Receive + done: where the file was saved, e.g. `.../report (1).pdf`.
    pub saved_path: Option<PathBuf>,
}

/// Why [`InputBackend::try_inject`] did not queue an event.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum InjectError {
    /// The bounded injection queue is full: the viewer sends faster than
    /// events can be injected. The host session ends with `ProtocolError`.
    QueueFull,
    /// Injection is not available (no permission, injector thread gone...).
    /// The event is dropped; the session continues.
    Unavailable(String),
}

/// Maps 1:1 onto the UI's `SessionInfo` (apps/desktop/src/lib/bridge/contract.ts).
#[derive(Debug, Clone, PartialEq)]
pub struct SessionSnapshot {
    /// Session id.
    pub id: SessionId,
    /// Our role.
    pub role: Role,
    /// The other device.
    pub peer_id: PeerId,
    /// Peer's display name, once its hello arrived.
    pub peer_name: Option<String>,
    /// Peer's OS, once its hello arrived.
    pub peer_os: Option<String>,
    /// Current state.
    pub state: SessionState,
    /// English, human readable — for logs and the CLI. **UIs must use
    /// [`Self::reason_code`]** (localised, ARCHITECTURE §5.2.1).
    pub reason: Option<String>,
    /// Machine-readable reason, set whenever `reason` is.
    pub reason_code: Option<ReasonCode>,
    /// With `ReasonCode::WrongPassword`: attempts the viewer has left.
    pub attempts_left: Option<u32>,
    /// The peer's ed25519 identity key, once the secure channel verified it.
    /// The app pins it on the first `Connected` and passes it back as
    /// [`ConnectOptions::expected_key`].
    pub peer_key: Option<[u8; 32]>,
    /// Human-readable fingerprint of [`Self::peer_key`] (`fingerprint_of`).
    pub peer_fingerprint: Option<String>,
    /// Permissions in force once connected.
    pub granted: Option<Permissions>,
    /// Creation time, ms since the UNIX epoch.
    pub started_ms: u64,
}

/// Everything the service reports. Delivered in order on the receiver
/// returned by [`Service::start`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum ServiceEvent {
    /// Rendezvous connection state changed.
    NetStatus(NetStatus),
    /// A session (either role) changed. Always carries the full snapshot.
    SessionUpdated(SessionSnapshot),
    /// Host: a viewer waits for the local user's decision
    /// ([`Service::respond_incoming`]).
    IncomingRequest {
        /// Pass to [`Service::respond_incoming`]. Equals the host session id.
        request_id: RequestId,
        /// Who is asking.
        peer_id: PeerId,
        /// The viewer's hello.
        peer: PeerInfo,
        /// Permissions the viewer asked for.
        requested: Permissions,
        /// When the host gives up waiting and declines on its own
        /// (`Rejected{Timeout}`), ms since the UNIX epoch.
        expires_ms: u64,
    },
    /// Host: the request was withdrawn (viewer left), timed out or the
    /// service shut down before the user answered.
    IncomingCancelled {
        /// The request that is gone.
        request_id: RequestId,
    },
    /// Viewer: the host's display list (on connect and after a display switch).
    Displays {
        /// Session.
        session_id: SessionId,
        /// All host displays.
        displays: Vec<DisplayInfo>,
        /// Index being streamed.
        active: u32,
    },
    /// Once per `Tuning::stats_interval` while connected. Viewer: frames
    /// received; host: frames sent.
    Stats {
        /// Session.
        session_id: SessionId,
        /// Frames per second over the last interval.
        fps: f32,
        /// Video payload kbit/s over the last interval.
        kbps: f32,
        /// Last measured round trip (Ping/Pong every 5 s).
        latency_ms: Option<u32>,
    },
    /// Emitted for sent (`from_me`) and received messages.
    Chat {
        /// Session.
        session_id: SessionId,
        /// `true` for messages this device sent.
        from_me: bool,
        /// Message text.
        text: String,
        /// Local time, ms since the UNIX epoch.
        ts_ms: u64,
    },
    /// Peer clipboard text that was applied locally (informational).
    Clipboard {
        /// Session.
        session_id: SessionId,
        /// The text now on the local clipboard.
        text: String,
    },
    /// Host: a viewer presented a wrong unattended-access password (emitted for
    /// every wrong guess; attempts refused while locked are not counted).
    AuthFailed {
        /// The viewer.
        peer_id: PeerId,
        /// The viewer's display name, if its hello arrived.
        peer_name: Option<String>,
        /// Wrong passwords from this viewer key since its last success.
        failures: u32,
        /// Password authentication is refused (for this key, or for everyone
        /// after a burst of failures) until then, ms since the UNIX epoch.
        locked_until_ms: Option<u64>,
    },
    /// The rendezvous server reported a problem (ID conflict, version...).
    ServerError {
        /// Human readable.
        message: String,
    },
    /// A file transfer was created, changed state or made progress (progress
    /// at most every 250 ms per transfer; every state change). Always the
    /// full snapshot.
    Transfer(TransferInfo),
}

/// Receives every decoded-ready frame of a viewer session. Return `false` when
/// the sink is gone (e.g. the UI channel closed) so the session can drop it.
/// The session sends `FrameAck` after the sink returns.
pub type VideoSink = Arc<dyn Fn(&VideoFrame) -> bool + Send + Sync>;

/// Device-level service. Cheap to clone.
#[derive(Clone)]
pub struct Service {
    inner: Arc<service::Inner>,
}

impl Service {
    /// Starts the rendezvous connection and the session supervisor.
    /// Must be called inside a Tokio runtime.
    pub fn start(cfg: ServiceConfig, backends: Backends) -> (Service, mpsc::UnboundedReceiver<ServiceEvent>) {
        Self::start_with(cfg, backends, Tuning::default())
    }

    /// [`Service::start`] with custom timings (tests, tools).
    /// Must be called inside a Tokio runtime.
    pub fn start_with(
        cfg: ServiceConfig,
        backends: Backends,
        tuning: Tuning,
    ) -> (Service, mpsc::UnboundedReceiver<ServiceEvent>) {
        let (inner, events) = service::Inner::start(cfg, backends, tuning);
        (Service { inner }, events)
    }

    /// This device's address (derived from the identity key; valid even
    /// while offline).
    pub fn local_id(&self) -> PeerId {
        self.inner.identity.peer_id()
    }

    /// Current rendezvous connection state.
    pub fn net_status(&self) -> NetStatus {
        self.inner.rdv.status()
    }
    /// Switch rendezvous server (`host` or `host:port`); reconnects at once.
    /// Running sessions are not affected (they use the relay directly).
    pub fn set_server(&self, server: String) {
        self.inner.set_server(server)
    }
    /// Change the name / OS sent in future hellos.
    pub fn set_local_info(&self, info: PeerInfo) {
        self.inner.set_local_info(info)
    }
    /// Change how *future* authentications are answered. Sessions already
    /// connected keep their permissions (use [`Service::update_permissions`]).
    pub fn set_host_policy(&self, policy: HostPolicy) {
        self.inner.set_host_policy(policy)
    }

    /// Start a viewer session. Returns immediately (state `Connecting`).
    /// If a live session to `target` exists, returns that one instead.
    ///
    /// Errors: [`SessionError::SelfConnect`], [`SessionError::Offline`] (not
    /// registered with the server right now), `InvalidState` after
    /// [`Service::shutdown`]. Everything later (peer offline, declined, wrong
    /// password...) is reported through `SessionUpdated`.
    pub fn connect(&self, target: PeerId, password: Option<String>) -> Result<SessionSnapshot> {
        self.connect_with(target, ConnectOptions { password, ..ConnectOptions::default() })
    }
    /// [`Service::connect`] with options: key pinning and the permissions to
    /// ask for. With [`ConnectOptions::expected_key`] set, a host whose key
    /// differs fails with [`ReasonCode::IdentityChanged`] before anything is
    /// sent to it. Same errors as [`Service::connect`].
    pub fn connect_with(&self, target: PeerId, options: ConnectOptions) -> Result<SessionSnapshot> {
        self.inner.connect(target, options)
    }
    /// End a session (sends `Close`; host sessions release held keys). On an
    /// already ended session this dismisses it from [`Service::sessions`].
    pub fn disconnect(&self, session_id: &str) -> Result<()> {
        self.inner.disconnect(session_id)
    }
    /// Live sessions plus up to `Tuning::max_ended_sessions` ended ones that
    /// were not dismissed yet, oldest first.
    pub fn sessions(&self) -> Vec<SessionSnapshot> {
        self.inner.sessions()
    }

    // ---- viewer controls
    /// Replaces any previous sink and requests a keyframe.
    /// May be called before the session is connected.
    pub fn attach_video(&self, session_id: &str, sink: VideoSink) -> Result<()> {
        self.inner.viewer_cmd(session_id, session::Need::NotEnded, session::Cmd::AttachVideo(sink))
    }
    /// Send input to the host. Needs a connected viewer session; events are
    /// silently dropped while the host has not granted `control_input`.
    /// Send small batches (one UI frame's worth): the per-session send queue
    /// is bounded, and a queue that overflows ends the session.
    pub fn send_input(&self, session_id: &str, events: Vec<InputEvent>) -> Result<()> {
        self.inner.viewer_cmd(session_id, session::Need::Connected, session::Cmd::Input(events))
    }
    /// Answer a password prompt (`Authenticating` with reason code
    /// `PasswordRequired` or `WrongPassword`; `InvalidState` otherwise).
    pub fn submit_password(&self, session_id: &str, password: String) -> Result<()> {
        self.inner.viewer_cmd(session_id, session::Need::Authenticating, session::Cmd::Password(password))
    }
    /// Ask the host to stream another display (answered with `Displays`).
    pub fn select_display(&self, session_id: &str, index: u32) -> Result<()> {
        self.inner.viewer_cmd(session_id, session::Need::Connected, session::Cmd::SelectDisplay(index))
    }
    /// Ask the host for another quality preset.
    pub fn set_quality(&self, session_id: &str, quality: Quality) -> Result<()> {
        self.inner.viewer_cmd(session_id, session::Need::Connected, session::Cmd::Quality(quality))
    }
    /// Send a chat message (viewer **or host** session, connected). Emits
    /// `Chat { from_me: true }`.
    pub fn send_chat(&self, session_id: &str, text: String) -> Result<()> {
        self.inner.any_cmd(session_id, session::Need::Connected, session::Cmd::Chat(text))
    }
    /// Push clipboard text to the peer now (either role; needs the
    /// `clipboard` permission, independent of the sync toggle).
    pub fn send_clipboard_text(&self, session_id: &str, text: String) -> Result<()> {
        self.inner.any_cmd(session_id, session::Need::Clipboard, session::Cmd::ClipboardText(text))
    }
    /// Turn automatic two-way clipboard sync on/off (default on; only active
    /// while `clipboard` is granted). Works for both roles.
    pub fn set_clipboard_sync(&self, session_id: &str, enabled: bool) -> Result<()> {
        self.inner.any_cmd(session_id, session::Need::NotEnded, session::Cmd::ClipboardSync(enabled))
    }

    // ---- file transfer (either role, ARCHITECTURE §3.1)
    /// Send files to the peer (absolute paths). Needs a connected session with
    /// `file_transfer` granted (`InvalidState` otherwise). Returns one
    /// transfer per path, in order, each already announced as
    /// [`ServiceEvent::Transfer`]: `Waiting` for a file, or already `Failed`
    /// with [`TransferReason::Folder`] for a folder and
    /// [`TransferReason::ReadFailed`] for a path that is relative, missing,
    /// unreadable or not a regular file. Files go one at a time; the rest wait.
    /// An empty list sends nothing and only checks that files could be sent
    /// now (e.g. before opening a file picker).
    ///
    /// Reads each path's metadata (a quick file-system call per path, but
    /// one that can stall on a network drive: call it off the UI thread).
    pub fn send_files(&self, session_id: &str, paths: Vec<PathBuf>) -> Result<Vec<TransferInfo>> {
        self.inner.send_files(session_id, paths)
    }
    /// Stop a waiting or active transfer (either direction). `NotFound` for
    /// an unknown session or transfer; a transfer that has already finished
    /// is left as it is (`Ok`). Once every byte was sent the transfer can no
    /// longer be stopped and finishes as `Done`.
    pub fn cancel_transfer(&self, session_id: &str, transfer_id: TransferId) -> Result<()> {
        self.inner.cancel_transfer(session_id, transfer_id)
    }
    /// Where a received file was saved: only for a `Receive` transfer that is
    /// `Done` and still remembered (see the module docs). For "show in
    /// folder"; never open or run the file.
    pub fn received_file(&self, session_id: &str, transfer_id: TransferId) -> Option<PathBuf> {
        self.inner.received_file(session_id, transfer_id)
    }

    // ---- host controls
    /// Answer an `IncomingRequest`. `granted: None` ⇒ the policy's default
    /// permissions. Granted permissions are limited to what the viewer
    /// requested. `NotFound` if the request is gone (answered, timed out,
    /// withdrawn).
    pub fn respond_incoming(&self, request_id: &str, accept: bool, granted: Option<Permissions>) -> Result<()> {
        self.inner.respond_incoming(request_id, accept, granted)
    }
    /// Change the permissions of a connected host session (sends
    /// `PermissionsChanged`; revoking `control_input` releases held keys).
    pub fn update_permissions(&self, session_id: &str, granted: Permissions) -> Result<()> {
        self.inner.host_cmd(session_id, session::Cmd::Permissions(granted))
    }

    /// Close every session and the rendezvous connection.
    pub fn shutdown(&self) {
        self.inner.shutdown()
    }
}

/// Encode a frame as one ARCHITECTURE §5.3 packet for the UI's video channel.
pub fn encode_video_packet(frame: &VideoFrame) -> Vec<u8> {
    packet::encode(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_are_thread_safe() {
        // Tauri keeps the service in managed state (Send + Sync + 'static).
        fn assert_send_sync<T: Send + Sync + 'static>() {}
        assert_send_sync::<Service>();
        assert_send_sync::<Backends>();
        assert_send_sync::<SessionError>();
        assert_send_sync::<ServiceEvent>();
    }

    /// `SessionReasonCode` union from the UI contract.
    fn contract_reason_codes() -> Vec<String> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/desktop/src/lib/bridge/contract.ts");
        let ts = std::fs::read_to_string(path).expect("contract.ts is readable");
        let start = ts.find("export type SessionReasonCode =").expect("SessionReasonCode in contract.ts");
        let body = &ts[start..];
        let body = &body[..body.find(';').expect("end of the union")];
        body.split('"').skip(1).step_by(2).map(str::to_string).collect()
    }

    /// String literals of `export type <name> = ...;` in contract.ts (block
    /// comments, which may hold `;` and quotes, are skipped).
    fn contract_union(name: &str) -> Vec<String> {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/desktop/src/lib/bridge/contract.ts");
        let raw = std::fs::read_to_string(path).expect("contract.ts is readable");
        let (mut ts, mut rest) = (String::new(), raw.as_str());
        while let Some(i) = rest.find("/*") {
            ts.push_str(&rest[..i]);
            rest = rest[i..].find("*/").map_or("", |j| &rest[i + j + 2..]);
        }
        ts.push_str(rest);
        let start = ts.find(&format!("export type {name} =")).expect("union in contract.ts");
        let body = &ts[start..];
        let body = &body[..body.find(';').expect("end of the union")];
        body.lines()
            .map(|l| l.split("//").next().unwrap_or(""))
            .flat_map(|l| l.split('"').skip(1).step_by(2).map(str::to_string).collect::<Vec<_>>())
            .collect()
    }

    #[test]
    fn transfer_reasons_match_the_ui_contract() {
        let mut ours: Vec<String> = TransferReason::ALL.iter().map(|r| r.as_str().to_string()).collect();
        let mut theirs = contract_union("TransferReasonCode");
        ours.sort();
        theirs.sort();
        assert_eq!(ours, theirs, "kr_session::TransferReason vs contract.ts TransferReasonCode");
        assert_eq!(TransferReason::PeerCancelled.to_string(), "peer_cancelled");
        assert!(TransferState::Cancelled.is_finished() && !TransferState::Active.is_finished());
    }

    #[test]
    fn reason_codes_match_the_ui_contract() {
        let ours: Vec<String> = ReasonCode::ALL.iter().map(|c| c.as_str().to_string()).collect();
        let (mut a, mut b) = (ours.clone(), contract_reason_codes());
        a.sort();
        b.sort();
        assert_eq!(a, b, "kr_session::ReasonCode vs contract.ts SessionReasonCode");
        // snake_case and unique
        let unique: std::collections::HashSet<_> = ours.iter().collect();
        assert_eq!(unique.len(), ours.len());
        assert!(ours.iter().all(|s| s.chars().all(|c| c.is_ascii_lowercase() || c == '_')));
        assert_eq!(ReasonCode::WrongPassword.to_string(), "wrong_password");
    }
}
