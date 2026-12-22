//! Plumbing shared by viewer and host sessions.

use std::future::Future;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use kr_net::{ConnectFailure, NetError, SessionMsg, SessionSender};
use kr_proto::session::{CloseReason, RejectReason};
use tokio::sync::{Notify, broadcast, mpsc};
use tokio::task::JoinHandle;

use crate::{
    ClipboardData, InputEvent, MAX_PASSWORD_ATTEMPTS, Permissions, Quality, ReasonCode, Role, SessionSnapshot,
    SessionState, VideoFrame, VideoSink,
};

/// Commands from the [`crate::Service`] API to a session task. No `Debug`:
/// it carries passwords and clipboard text.
pub(crate) enum Cmd {
    AttachVideo(VideoSink),
    Input(Vec<InputEvent>),
    Password(String),
    SelectDisplay(u32),
    Quality(Quality),
    Chat(String),
    ClipboardText(String),
    ClipboardSync(bool),
    Permissions(Permissions),
    /// Files to send (already registered with the service as `Waiting`).
    SendFiles(Vec<crate::transfer::SendJob>),
    CancelTransfer(crate::TransferId),
    Disconnect,
}

/// State a command needs (checked against the snapshot before sending).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Need {
    NotEnded,
    Connected,
    Authenticating,
    /// Connected and `clipboard` granted.
    Clipboard,
    /// Connected and `file_transfer` granted.
    FileTransfer,
}

// ------------------------------------------------------------------ reasons

/// Why a session waits / ended: the machine code the UI translates, plus the
/// English text for logs and the CLI. The only way a reason gets into a
/// snapshot ([`Reason::apply`]), so `reason` never appears without `reason_code`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Reason {
    pub code: ReasonCode,
    /// Only with `ReasonCode::WrongPassword`.
    pub attempts_left: Option<u32>,
    /// English text replacing the default for `code` (carries error details).
    pub detail: Option<String>,
}

impl Reason {
    pub fn new(code: ReasonCode) -> Self {
        Self { code, attempts_left: None, detail: None }
    }

    pub fn with_detail(code: ReasonCode, detail: impl Into<String>) -> Self {
        Self { code, attempts_left: None, detail: Some(detail.into()) }
    }

    /// After the `failures`-th wrong password.
    pub fn wrong_password(failures: u32) -> Self {
        Self {
            code: ReasonCode::WrongPassword,
            attempts_left: Some(MAX_PASSWORD_ATTEMPTS.saturating_sub(failures)),
            detail: None,
        }
    }

    /// English text (logs, CLI).
    pub fn text(&self, role: Role) -> String {
        self.detail.clone().unwrap_or_else(|| english(self.code, role, self.attempts_left))
    }

    /// Write `reason`, `reason_code` and `attempts_left` together.
    pub fn apply(self, s: &mut SessionSnapshot) {
        s.reason = Some(self.text(s.role));
        s.reason_code = Some(self.code);
        s.attempts_left = self.attempts_left;
    }
}

/// Clear `reason`, `reason_code` and `attempts_left` together.
pub(crate) fn clear_reason(s: &mut SessionSnapshot) {
    s.reason = None;
    s.reason_code = None;
    s.attempts_left = None;
}

/// Default English text for a code. Wording depends on our role where the
/// same code reads differently from each side.
pub(crate) fn english(code: ReasonCode, role: Role, attempts_left: Option<u32>) -> String {
    use ReasonCode as R;
    let host = role == Role::Host;
    let text = match code {
        R::PasswordRequired => "Password required",
        R::WrongPassword => {
            return match attempts_left {
                Some(1) => "Wrong password. 1 attempt left.".into(),
                Some(n) if n > 1 => format!("Wrong password. {n} attempts left."),
                _ => "Wrong password.".into(),
            };
        }
        R::TooManyAttempts => "Too many wrong password attempts.",
        R::Declined => "The remote user declined the connection.",
        R::AcceptTimeout if host => "Nobody answered the connection request in time.",
        R::AcceptTimeout => "The remote user did not respond in time.",
        R::IncomingDisabled if host => "Incoming connections are turned off.",
        R::IncomingDisabled => "The remote device is not accepting connections.",
        R::PeerOffline => "The remote device is offline.",
        R::PeerNotFound => "No device with this ID is online.",
        R::SelfConnect => "You can't connect to your own device.",
        R::RateLimited => "Too many connection attempts. Try again in a moment.",
        R::ServerBusy => "The server is busy. Try again later.",
        R::ServerUnreachable => "Not connected to the server.",
        R::IdentityMismatch if host => "The viewer's identity could not be verified.",
        R::IdentityMismatch => "The remote device's identity could not be verified.",
        R::IdentityChanged => {
            "The remote device's identity has changed since your last connection. It may be an impersonator."
        }
        R::AuthTimeout if host => "The viewer did not authenticate in time.",
        R::AuthTimeout => "You did not enter the password in time.",
        R::HandshakeTimeout => "Timed out setting up the secure connection.",
        R::NetworkError => "Network error.",
        R::ConnectionLost => "The connection was lost.",
        R::TimedOut => "The connection timed out.",
        R::ProtocolError => "The session ended because of a protocol error.",
        R::EndedByMe if host => "You ended the session.",
        R::EndedByMe => "Disconnected.",
        R::EndedByPeer if host => "The viewer ended the session.",
        R::EndedByPeer => "The remote device ended the session.",
        R::DeclinedByMe => "You declined the connection.",
        R::ViewerCancelled => "The viewer cancelled the request.",
        R::ViewerLeft => "The viewer left before connecting.",
        R::CaptureFailed if host => "Screen sharing failed.",
        R::CaptureFailed => "The remote device could not share its screen.",
        R::Other => "The session ended.",
    };
    text.into()
}

/// How a session ended.
#[derive(Debug, Clone)]
pub(crate) struct End {
    pub state: SessionState,
    pub reason: Reason,
}

impl End {
    pub fn closed(code: ReasonCode) -> Self {
        Self { state: SessionState::Closed, reason: Reason::new(code) }
    }
    pub fn failed(code: ReasonCode) -> Self {
        Self { state: SessionState::Failed, reason: Reason::new(code) }
    }
    pub fn closed_detail(code: ReasonCode, detail: impl Into<String>) -> Self {
        Self { state: SessionState::Closed, reason: Reason::with_detail(code, detail) }
    }
    pub fn failed_detail(code: ReasonCode, detail: impl Into<String>) -> Self {
        Self { state: SessionState::Failed, reason: Reason::with_detail(code, detail) }
    }
}

/// Things a session may receive before it is connected and must remember.
#[derive(Default)]
pub(crate) struct Early {
    pub sink: Option<VideoSink>,
    pub password: Option<String>,
    pub clip_sync: Option<bool>,
}

/// Await `fut` while serving API commands. `Disconnect` aborts with
/// `End::closed(EndedByMe)`.
pub(crate) async fn serve_cmds_until<F: Future>(
    fut: F,
    cmds: &mut mpsc::UnboundedReceiver<Cmd>,
    early: &mut Early,
) -> Result<F::Output, End> {
    tokio::pin!(fut);
    loop {
        tokio::select! {
            out = &mut fut => return Ok(out),
            cmd = cmds.recv() => match cmd {
                None | Some(Cmd::Disconnect) => return Err(End::closed(ReasonCode::EndedByMe)),
                Some(Cmd::AttachVideo(sink)) => early.sink = Some(sink),
                Some(Cmd::Password(p)) => early.password = Some(p),
                Some(Cmd::ClipboardSync(on)) => early.clip_sync = Some(on),
                Some(_) => {}
            },
        }
    }
}

// ------------------------------------------------------------------ outbox

/// Messages queued for the writer at most. Beyond that the peer is not
/// reading (or the link is far too slow) and the session ends.
pub(crate) const OUTBOX_CAPACITY: usize = 256;

/// Ordered, non-blocking, bounded send queue in front of a [`SessionSender`],
/// so a slow socket never stalls the session's event loop and a peer that
/// stops reading cannot make us buffer without limit.
#[derive(Clone)]
pub(crate) struct Outbox {
    tx: mpsc::Sender<SessionMsg>,
    overflow: Arc<Overflow>,
}

#[derive(Default)]
struct Overflow {
    hit: AtomicBool,
    notify: Notify,
}

impl Outbox {
    /// Queue `msg`. `false` if it was not queued: the writer has stopped, or
    /// the queue is full, in which case [`Outbox::overflowed`] resolves and
    /// the session must end.
    pub fn send(&self, msg: SessionMsg) -> bool {
        match self.tx.try_send(msg) {
            Ok(()) => true,
            Err(mpsc::error::TrySendError::Full(_)) => {
                if !self.overflow.hit.swap(true, Ordering::SeqCst) {
                    tracing::warn!(capacity = OUTBOX_CAPACITY, "send queue full; the peer is not reading");
                }
                self.overflow.notify.notify_one();
                false
            }
            Err(mpsc::error::TrySendError::Closed(_)) => false,
        }
    }

    /// Resolves once a message was refused because the queue was full.
    pub async fn overflowed(&self) {
        loop {
            if self.overflow.hit.load(Ordering::SeqCst) {
                return;
            }
            self.overflow.notify.notified().await;
        }
    }
}

#[cfg(test)]
impl Outbox {
    /// An outbox whose queue nobody drains (tests).
    pub(crate) fn detached() -> (Self, mpsc::Receiver<SessionMsg>) {
        let (tx, rx) = mpsc::channel(OUTBOX_CAPACITY);
        (Self { tx, overflow: Arc::default() }, rx)
    }
}

/// The session ending for a full [`Outbox`].
pub(crate) fn outbox_overflow() -> End {
    End::failed_detail(ReasonCode::NetworkError, "The connection is too slow: the other side stopped receiving.")
}

/// Spawn the writer task. It ends with `Ok(())` when every [`Outbox`] clone
/// is dropped (after flushing what was queued) or with the first fatal
/// write error.
pub(crate) fn spawn_writer(sender: SessionSender) -> (Outbox, JoinHandle<Result<(), NetError>>) {
    let (tx, mut rx) = mpsc::channel::<SessionMsg>(OUTBOX_CAPACITY);
    let task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            match sender.send(&msg).await {
                Ok(()) => {}
                Err(NetError::MessageTooLarge(n)) => tracing::warn!(len = n, "dropping oversized session message"),
                Err(e) => return Err(e),
            }
        }
        Ok(())
    });
    (Outbox { tx, overflow: Arc::default() }, task)
}

// ------------------------------------------------------------------ helpers

pub(crate) fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Random 64-bit value (OS RNG; time-based fallback never panics).
pub(crate) fn random_u64() -> u64 {
    let mut b = [0u8; 8];
    if getrandom::fill(&mut b).is_err() {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        return (nanos as u64) ^ ((nanos >> 64) as u64).rotate_left(17) ^ 0x9E37_79B9_7F4A_7C15;
    }
    u64::from_le_bytes(b)
}

/// 16 hex chars.
pub(crate) fn random_id() -> String {
    format!("{:016x}", random_u64())
}

/// Pending forever when there is no receiver.
pub(crate) async fn recv_clipboard(rx: &mut Option<broadcast::Receiver<ClipboardData>>) -> Option<ClipboardData> {
    let Some(r) = rx.as_mut() else {
        return std::future::pending().await;
    };
    loop {
        match r.recv().await {
            Ok(data) => return Some(data),
            Err(broadcast::error::RecvError::Lagged(n)) => {
                tracing::debug!(skipped = n, "clipboard subscriber lagged");
            }
            Err(broadcast::error::RecvError::Closed) => {
                *rx = None;
                return None;
            }
        }
    }
}

/// Pending forever when `at` is `None`.
pub(crate) async fn sleep_until_opt(at: Option<tokio::time::Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

pub(crate) fn intersect(a: Permissions, b: Permissions) -> Permissions {
    Permissions {
        view: a.view && b.view,
        control_input: a.control_input && b.control_input,
        clipboard: a.clipboard && b.clipboard,
        file_transfer: a.file_transfer && b.file_transfer,
    }
}

/// Bytes of video payload in a frame (for kbps).
pub(crate) fn frame_bytes(f: &VideoFrame) -> u64 {
    f.rects.iter().map(|r| r.data.len() as u64).sum()
}

/// Frames / bytes over an interval.
pub(crate) struct RateMeter {
    frames: u64,
    bytes: u64,
    since: Instant,
}

impl RateMeter {
    pub fn new() -> Self {
        Self { frames: 0, bytes: 0, since: Instant::now() }
    }
    pub fn add(&mut self, bytes: u64) {
        self.frames += 1;
        self.bytes += bytes;
    }
    /// (fps, kbps) since the last call.
    pub fn take(&mut self) -> (f32, f32) {
        let secs = self.since.elapsed().as_secs_f64().max(1e-3);
        let out = ((self.frames as f64 / secs) as f32, (self.bytes as f64 * 8.0 / 1000.0 / secs) as f32);
        *self = Self::new();
        out
    }
}

/// Latency from a Pong to our own Ping (`sent_ms` is our clock).
pub(crate) fn rtt_ms(sent_ms: u64) -> Option<u32> {
    let now = now_ms();
    (now >= sent_ms).then(|| u32::try_from(now - sent_ms).unwrap_or(u32::MAX))
}

/// Interval whose first tick is one period from now.
pub(crate) fn interval(period: Duration) -> tokio::time::Interval {
    let period = period.max(Duration::from_millis(1));
    let mut i = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    i.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    i
}

// ------------------------------------------------------------------ error → reason mapping

/// `RendezvousHandle::connect` failures (viewer).
pub(crate) fn connect_error(e: &NetError) -> End {
    use ReasonCode as R;
    match e {
        NetError::ConnectFailed(ConnectFailure::PeerOffline) => End::failed(R::PeerOffline),
        NetError::ConnectFailed(ConnectFailure::PeerNotFound) => End::failed(R::PeerNotFound),
        NetError::ConnectFailed(ConnectFailure::SelfConnect) => End::failed(R::SelfConnect),
        NetError::ConnectFailed(ConnectFailure::RateLimited) => End::failed(R::RateLimited),
        NetError::ConnectFailed(ConnectFailure::ServerBusy) => End::failed(R::ServerBusy),
        NetError::NotConnected | NetError::Disconnected | NetError::Shutdown => End::failed(R::ServerUnreachable),
        NetError::Timeout(_) => End::failed_detail(R::ServerUnreachable, "The server did not answer in time."),
        other => network_error(other),
    }
}

/// `open_viewer_channel` / `open_host_channel` failures.
pub(crate) fn channel_error(e: &NetError) -> End {
    use ReasonCode as R;
    match e {
        NetError::IdentityMismatch | NetError::BadSignature => End::failed(R::IdentityMismatch),
        NetError::Timeout(_) => End::failed(R::HandshakeTimeout),
        NetError::Protocol(_) => {
            End::failed_detail(R::ProtocolError, format!("Could not set up the secure connection: {e}"))
        }
        other => End::failed_detail(R::NetworkError, format!("Could not set up the secure connection: {other}")),
    }
}

/// Errors on an established channel.
pub(crate) fn network_error(e: &NetError) -> End {
    let code = match e {
        // Includes a peer exceeding the (pre-auth) message size limit.
        NetError::Protocol(_) | NetError::MessageTooLarge(_) => ReasonCode::ProtocolError,
        _ => ReasonCode::NetworkError,
    };
    End::failed_detail(code, format!("Connection error: {e}"))
}

/// Viewer: the host's terminal `AuthResult::Rejected`.
pub(crate) fn rejected(r: RejectReason) -> End {
    End::failed(match r {
        RejectReason::DeclinedByUser => ReasonCode::Declined,
        RejectReason::WrongPassword => ReasonCode::WrongPassword,
        RejectReason::Timeout => ReasonCode::AcceptTimeout,
        RejectReason::TooManyAttempts => ReasonCode::TooManyAttempts,
        RejectReason::HostBusy => ReasonCode::IncomingDisabled,
        RejectReason::AuthTimeout => ReasonCode::AuthTimeout,
    })
}

/// The peer sent `Close` on an established session.
pub(crate) fn peer_closed(r: CloseReason) -> End {
    match r {
        CloseReason::UserClosed | CloseReason::HostEnded => End::closed(ReasonCode::EndedByPeer),
        CloseReason::ProtocolError => End::failed(ReasonCode::ProtocolError),
        CloseReason::Timeout => End::failed_detail(ReasonCode::TimedOut, "The other side reported a timeout."),
        CloseReason::CaptureFailed => End::failed(ReasonCode::CaptureFailed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_password_wording() {
        let text = |f| Reason::wrong_password(f).text(Role::Viewer);
        assert_eq!(text(1), "Wrong password. 2 attempts left.");
        assert_eq!(text(2), "Wrong password. 1 attempt left.");
        assert_eq!(text(3), "Wrong password.");
        assert_eq!(Reason::wrong_password(1).attempts_left, Some(2));
        assert_eq!(Reason::wrong_password(9).attempts_left, Some(0));
    }

    #[tokio::test]
    async fn outbox_is_bounded_and_reports_overflow() {
        let (out, rx) = Outbox::detached();
        let pong = || SessionMsg::Pong { nonce: 1, sent_ms: 2 };
        assert!((0..OUTBOX_CAPACITY).all(|_| out.send(pong())));
        let wait = |out: Outbox| async move {
            tokio::time::timeout(Duration::from_millis(50), out.overflowed()).await.is_ok()
        };
        assert!(!wait(out.clone()).await, "full but nothing refused yet");
        assert!(!out.send(pong()), "the 257th message is refused");
        assert!(wait(out.clone()).await);
        assert!(wait(out.clone()).await, "stays overflowed");
        drop(rx);
        assert!(!out.send(pong()), "writer gone");
    }

    #[test]
    fn every_code_has_text_for_both_roles() {
        for &code in ReasonCode::ALL {
            for role in [Role::Viewer, Role::Host] {
                assert!(!english(code, role, None).is_empty(), "{code:?}");
            }
        }
        assert_eq!(english(ReasonCode::EndedByMe, Role::Viewer, None), "Disconnected.");
        assert_eq!(english(ReasonCode::EndedByMe, Role::Host, None), "You ended the session.");
    }

    #[test]
    fn apply_sets_all_three_fields() {
        let mut s = SessionSnapshot {
            id: "x".into(),
            role: Role::Viewer,
            peer_id: kr_proto::PeerId::new(123_456_789).unwrap(),
            peer_name: None,
            peer_os: None,
            state: SessionState::Authenticating,
            reason: None,
            reason_code: None,
            attempts_left: None,
            peer_key: None,
            peer_fingerprint: None,
            granted: None,
            started_ms: 0,
        };
        Reason::wrong_password(1).apply(&mut s);
        assert_eq!(s.reason.as_deref(), Some("Wrong password. 2 attempts left."));
        assert_eq!((s.reason_code, s.attempts_left), (Some(ReasonCode::WrongPassword), Some(2)));
        Reason::with_detail(ReasonCode::CaptureFailed, "boom").apply(&mut s);
        assert_eq!((s.reason.as_deref(), s.reason_code, s.attempts_left), (Some("boom"), Some(ReasonCode::CaptureFailed), None));
        clear_reason(&mut s);
        assert_eq!((s.reason, s.reason_code, s.attempts_left), (None, None, None));
    }

    #[test]
    fn net_errors_map_to_codes() {
        use kr_proto::rendezvous::ConnectFailure as F;
        let code = |e: NetError| connect_error(&e).reason.code;
        assert_eq!(code(NetError::ConnectFailed(F::PeerOffline)), ReasonCode::PeerOffline);
        assert_eq!(code(NetError::ConnectFailed(F::PeerNotFound)), ReasonCode::PeerNotFound);
        assert_eq!(code(NetError::ConnectFailed(F::SelfConnect)), ReasonCode::SelfConnect);
        assert_eq!(code(NetError::ConnectFailed(F::RateLimited)), ReasonCode::RateLimited);
        assert_eq!(code(NetError::ConnectFailed(F::ServerBusy)), ReasonCode::ServerBusy);
        assert_eq!(code(NetError::NotConnected), ReasonCode::ServerUnreachable);
        assert_eq!(code(NetError::Disconnected), ReasonCode::ServerUnreachable);
        assert_eq!(code(NetError::Timeout("x")), ReasonCode::ServerUnreachable);
        assert_eq!(code(NetError::ChannelClosed), ReasonCode::NetworkError);
        assert_eq!(code(NetError::RelayNotAllowed("evil.example".into())), ReasonCode::NetworkError);
        let ch = |e: NetError| channel_error(&e).reason.code;
        assert_eq!(ch(NetError::IdentityMismatch), ReasonCode::IdentityMismatch);
        assert_eq!(ch(NetError::BadSignature), ReasonCode::IdentityMismatch);
        assert_eq!(ch(NetError::Timeout("x")), ReasonCode::HandshakeTimeout);
        assert_eq!(ch(NetError::Protocol("x".into())), ReasonCode::ProtocolError);
        assert_eq!(ch(NetError::Noise("x".into())), ReasonCode::NetworkError);
        assert_eq!(network_error(&NetError::Protocol("x".into())).reason.code, ReasonCode::ProtocolError);
        assert_eq!(rejected(RejectReason::HostBusy).reason.code, ReasonCode::IncomingDisabled);
        assert_eq!(rejected(RejectReason::Timeout).reason.code, ReasonCode::AcceptTimeout);
        assert_eq!(rejected(RejectReason::DeclinedByUser).reason.code, ReasonCode::Declined);
        assert_eq!(peer_closed(CloseReason::HostEnded).reason.code, ReasonCode::EndedByPeer);
        assert_eq!(peer_closed(CloseReason::UserClosed).state, SessionState::Closed);
        assert_eq!(peer_closed(CloseReason::CaptureFailed).reason.code, ReasonCode::CaptureFailed);
        assert_eq!(rejected(RejectReason::AuthTimeout).reason.code, ReasonCode::AuthTimeout);
        assert_eq!(network_error(&NetError::MessageTooLarge(1)).reason.code, ReasonCode::ProtocolError);
    }

    #[test]
    fn ids_are_hex() {
        let a = random_id();
        assert_eq!(a.len(), 16);
        assert!(a.chars().all(|c| c.is_ascii_hexdigit()));
        assert_ne!(a, random_id());
    }

    #[test]
    fn permission_intersection() {
        let p = intersect(Permissions::FULL, Permissions::VIEW_ONLY);
        assert_eq!(p, Permissions::VIEW_ONLY);
    }
}
