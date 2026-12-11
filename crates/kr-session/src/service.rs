//! The device-level service: rendezvous event loop, session registry and the
//! synchronous API behind [`crate::Service`].

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::Instant;

use kr_net::{ErrorCode, IncomingOffer, RendezvousEvent, RendezvousHandle};
use tokio::sync::{Semaphore, SemaphorePermit, mpsc, oneshot};
use tracing::{debug, info, warn};

use crate::session::{Cmd, End, Need, now_ms, random_id};
use crate::throttle::{AuthThrottle, Failure};
use crate::transfer::{Probe, SendJob, probe, send_name};
use crate::{
    Backends, ConnectOptions, HostPolicy, Identity, NetStatus, PeerId, PeerInfo, Permissions, ReasonCode, Result, Role,
    ServiceConfig, ServiceEvent, SessionError, SessionId, SessionSnapshot, SessionState, TransferDirection,
    TransferId, TransferInfo, TransferReason, TransferState, Tuning,
};

/// Host sessions that are connected at most; further offers are refused.
const MAX_CONNECTED_HOST_SESSIONS: usize = 16;
/// Host sessions not yet connected (secure channel, hello, password, prompt)
/// at most, in total and per viewer key. They time out on their own, so a
/// flood of unanswered offers can't lock legitimate viewers out for long, and
/// one key can't hold more than two slots.
const MAX_PRE_AUTH_HOST_SESSIONS: usize = 8;
const MAX_PRE_AUTH_PER_KEY: usize = 2;
/// argon2 verifications running at once (each takes ~19 MiB and a core).
const PASSWORD_CHECK_SLOTS: usize = 2;
/// Finished transfers remembered per session (for `received_file`).
const MAX_FINISHED_TRANSFERS: usize = 100;

/// Answer to an accept prompt.
pub(crate) enum Decision {
    Accept(Option<Permissions>),
    Decline,
}

struct Entry {
    snap: SessionSnapshot,
    cmd: mpsc::UnboundedSender<Cmd>,
    /// Host sessions: the viewer's key from the offer (for the per-key cap).
    offer_key: Option<[u8; 32]>,
    transfers: TransferBook,
}

/// The last reported snapshot of a session's transfers: every live one and
/// the last [`MAX_FINISHED_TRANSFERS`] finished ones.
#[derive(Default)]
struct TransferBook {
    all: HashMap<TransferId, TransferInfo>,
    /// Finished ids, oldest first.
    finished: VecDeque<TransferId>,
    /// Next id this side hands out (0 = none yet).
    next_id: TransferId,
}

impl TransferBook {
    /// A fresh id: odd for viewer sessions (1, 3, 5...), even for host ones.
    fn alloc(&mut self, role: Role) -> Result<TransferId> {
        if self.next_id == 0 {
            self.next_id = if role == Role::Viewer { 1 } else { 2 };
        }
        let id = self.next_id;
        self.next_id = id
            .checked_add(2)
            .ok_or_else(|| SessionError::InvalidState("no transfer ids left in this session".into()))?;
        Ok(id)
    }

    /// Store `info` unless that transfer has already finished. `false` if ignored.
    fn record(&mut self, info: &TransferInfo) -> bool {
        if self.all.get(&info.transfer_id).is_some_and(|t| t.state.is_finished()) {
            return false;
        }
        self.all.insert(info.transfer_id, info.clone());
        if info.state.is_finished() {
            self.finished.push_back(info.transfer_id);
            while self.finished.len() > MAX_FINISHED_TRANSFERS {
                if let Some(old) = self.finished.pop_front() {
                    self.all.remove(&old);
                }
            }
        }
        true
    }
}

struct State {
    local: PeerInfo,
    policy: HostPolicy,
    sessions: HashMap<SessionId, Entry>,
    /// Ended sessions, oldest first (pruned to `Tuning::max_ended_sessions`).
    ended: VecDeque<SessionId>,
    /// Pending accept prompts: request id (= host session id) → answer slot.
    requests: HashMap<String, oneshot::Sender<Decision>>,
    /// Wrong-password accounting across host sessions.
    throttle: AuthThrottle,
    shut_down: bool,
}

pub(crate) struct Inner {
    pub(crate) identity: Arc<Identity>,
    pub(crate) rdv: RendezvousHandle,
    pub(crate) backends: Backends,
    pub(crate) tuning: Tuning,
    /// Where received files are saved.
    pub(crate) downloads: PathBuf,
    /// Runtime captured at start, so API calls from non-Tokio threads can spawn.
    rt: tokio::runtime::Handle,
    events: mpsc::UnboundedSender<ServiceEvent>,
    state: Mutex<State>,
    password_checks: Semaphore,
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.rdv.shutdown();
    }
}

impl Inner {
    pub(crate) fn start(
        cfg: ServiceConfig,
        backends: Backends,
        tuning: Tuning,
    ) -> (Arc<Self>, mpsc::UnboundedReceiver<ServiceEvent>) {
        let rt = tokio::runtime::Handle::current();
        let (rdv, rdv_events) =
            kr_net::spawn_rendezvous_with(cfg.server, cfg.identity.clone(), tuning.rendezvous.clone());
        let (events, rx) = mpsc::unbounded_channel();
        let inner = Arc::new(Inner {
            identity: cfg.identity,
            rdv,
            backends,
            tuning,
            downloads: cfg.downloads,
            rt,
            events,
            state: Mutex::new(State {
                local: cfg.local,
                policy: cfg.host,
                sessions: HashMap::new(),
                ended: VecDeque::new(),
                requests: HashMap::new(),
                throttle: AuthThrottle::default(),
                shut_down: false,
            }),
            password_checks: Semaphore::new(PASSWORD_CHECK_SLOTS),
        });
        inner.rt.spawn(rendezvous_loop(Arc::downgrade(&inner), rdv_events));
        info!(id = %inner.identity.peer_id(), "session service started");
        (inner, rx)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        // A panic while holding the lock can't leave `State` inconsistent in a
        // way that matters more than taking the service down would.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub(crate) fn emit(&self, ev: ServiceEvent) {
        let _ = self.events.send(ev);
    }

    pub(crate) fn local_info(&self) -> PeerInfo {
        self.lock().local.clone()
    }

    pub(crate) fn policy(&self) -> HostPolicy {
        self.lock().policy.clone()
    }

    /// Mutate a session's snapshot; emits `SessionUpdated` if it changed.
    pub(crate) fn update(&self, id: &str, f: impl FnOnce(&mut SessionSnapshot)) {
        let mut st = self.lock();
        if let Some(e) = st.sessions.get_mut(id) {
            if e.snap.state.is_ended() {
                return;
            }
            let before = e.snap.clone();
            f(&mut e.snap);
            if e.snap != before {
                self.emit(ServiceEvent::SessionUpdated(e.snap.clone()));
            }
        }
    }

    /// Mark a session ended (once) and prune old ended sessions.
    pub(crate) fn finish(&self, id: &str, end: End) {
        let mut guard = self.lock();
        let st = &mut *guard;
        st.requests.remove(id);
        let Some(e) = st.sessions.get_mut(id) else { return };
        if e.snap.state.is_ended() {
            return;
        }
        // Normally the session task has already failed its transfers; this
        // catches files queued while it was ending.
        let mut live: Vec<TransferInfo> =
            e.transfers.all.values().filter(|t| !t.state.is_finished()).cloned().collect();
        live.sort_by_key(|t| t.transfer_id);
        for mut t in live {
            t.state = TransferState::Failed;
            t.reason = Some(TransferReason::ConnectionLost);
            e.transfers.record(&t);
            self.emit(ServiceEvent::Transfer(t));
        }
        e.snap.state = end.state;
        end.reason.apply(&mut e.snap);
        self.emit(ServiceEvent::SessionUpdated(e.snap.clone()));
        st.ended.push_back(id.to_string());
        while st.ended.len() > self.tuning.max_ended_sessions {
            if let Some(old) = st.ended.pop_front() {
                st.sessions.remove(&old);
            }
        }
    }

    /// Open an accept prompt slot for `request_id`.
    pub(crate) fn register_request(&self, request_id: &str) -> oneshot::Receiver<Decision> {
        let (tx, rx) = oneshot::channel();
        self.lock().requests.insert(request_id.to_string(), tx);
        rx
    }

    /// Remove a prompt slot (answered, timed out or withdrawn).
    pub(crate) fn take_request(&self, request_id: &str) {
        self.lock().requests.remove(request_id);
    }

    fn insert(
        &self,
        st: &mut State,
        role: Role,
        peer_id: PeerId,
        offer_key: Option<[u8; 32]>,
    ) -> (SessionSnapshot, mpsc::UnboundedReceiver<Cmd>) {
        let (cmd, cmd_rx) = mpsc::unbounded_channel();
        let snap = SessionSnapshot {
            id: random_id(),
            role,
            peer_id,
            peer_name: None,
            peer_os: None,
            state: SessionState::Connecting,
            reason: None,
            reason_code: None,
            attempts_left: None,
            peer_key: None,
            peer_fingerprint: None,
            granted: None,
            started_ms: now_ms(),
        };
        let entry = Entry { snap: snap.clone(), cmd, offer_key, transfers: TransferBook::default() };
        st.sessions.insert(snap.id.clone(), entry);
        self.emit(ServiceEvent::SessionUpdated(snap.clone()));
        (snap, cmd_rx)
    }

    fn spawn_host(self: &Arc<Self>, offer: IncomingOffer) {
        let (snap, cmd_rx) = {
            let mut st = self.lock();
            if st.shut_down {
                return;
            }
            if let Some(why) = refuse_offer(&st, &offer.from_public_key) {
                // debug: a flood of offers must not flood the log either.
                debug!(from = %offer.from, why, "refusing incoming offer");
                return;
            }
            self.insert(&mut st, Role::Host, offer.from, Some(offer.from_public_key))
        };
        info!(session = %snap.id, from = %offer.from, "incoming session");
        self.rt.spawn(crate::host::run(self.clone(), snap.id, offer, cmd_rx));
    }

    // ------------------------------------------------------------------ password throttle

    /// Password auth for `key` is refused until this instant, if now.
    pub(crate) fn auth_locked_until(&self, key: &[u8; 32]) -> Option<Instant> {
        self.lock().throttle.locked_until(key, Instant::now())
    }

    /// Record a wrong password and emit `AuthFailed`.
    pub(crate) fn auth_failed(&self, key: [u8; 32], peer_id: PeerId, peer_name: Option<String>) -> Failure {
        let now = Instant::now();
        let failure = self.lock().throttle.failure(key, now, &self.tuning);
        let locked_until_ms = failure.locked_until.map(|t| now_ms() + t.duration_since(now).as_millis() as u64);
        warn!(%peer_id, failures = failure.failures, locked = locked_until_ms.is_some(), "wrong password");
        self.emit(ServiceEvent::AuthFailed { peer_id, peer_name, failures: failure.failures, locked_until_ms });
        failure
    }

    pub(crate) fn auth_succeeded(&self, key: &[u8; 32]) {
        self.lock().throttle.success(key);
    }

    /// Bounds concurrent argon2 runs.
    pub(crate) async fn password_check_slot(&self) -> Option<SemaphorePermit<'_>> {
        self.password_checks.acquire().await.ok()
    }

    // ------------------------------------------------------------------ API

    pub(crate) fn set_server(&self, server: String) {
        info!(%server, "switching rendezvous server");
        self.rdv.set_server(server);
    }

    pub(crate) fn set_local_info(&self, info: PeerInfo) {
        self.lock().local = info;
    }

    pub(crate) fn set_host_policy(&self, policy: HostPolicy) {
        self.lock().policy = policy;
    }

    pub(crate) fn connect(self: &Arc<Self>, target: PeerId, options: ConnectOptions) -> Result<SessionSnapshot> {
        if target == self.identity.peer_id() {
            return Err(SessionError::SelfConnect);
        }
        let (snap, cmd_rx) = {
            let mut st = self.lock();
            if st.shut_down {
                return Err(SessionError::InvalidState("the service has been shut down".into()));
            }
            if let Some(e) = st
                .sessions
                .values()
                .find(|e| e.snap.role == Role::Viewer && e.snap.peer_id == target && !e.snap.state.is_ended())
            {
                return Ok(e.snap.clone());
            }
            if !matches!(self.rdv.status(), NetStatus::Online(_)) {
                return Err(SessionError::Offline);
            }
            self.insert(&mut st, Role::Viewer, target, None)
        };
        info!(session = %snap.id, %target, pinned = options.expected_key.is_some(), "connecting");
        let options = ConnectOptions { password: options.password.filter(|p| !p.is_empty()), ..options };
        self.rt.spawn(crate::viewer::run(self.clone(), snap.id.clone(), target, options, cmd_rx));
        Ok(snap)
    }

    pub(crate) fn disconnect(&self, id: &str) -> Result<()> {
        let mut guard = self.lock();
        let st = &mut *guard;
        let Some(e) = st.sessions.get(id) else {
            return Err(SessionError::NotFound(id.to_string()));
        };
        if e.snap.state.is_ended() {
            st.sessions.remove(id);
            st.ended.retain(|x| x != id);
        } else {
            let _ = e.cmd.send(Cmd::Disconnect);
        }
        Ok(())
    }

    pub(crate) fn sessions(&self) -> Vec<SessionSnapshot> {
        let mut all: Vec<SessionSnapshot> = self.lock().sessions.values().map(|e| e.snap.clone()).collect();
        all.sort_by(|a, b| a.started_ms.cmp(&b.started_ms).then_with(|| a.id.cmp(&b.id)));
        all
    }

    fn send_cmd(&self, id: &str, role: Option<Role>, need: Need, cmd: Cmd) -> Result<()> {
        let st = self.lock();
        let e = st.sessions.get(id).ok_or_else(|| SessionError::NotFound(id.to_string()))?;
        if let Some(role) = role
            && e.snap.role != role
        {
            return Err(SessionError::InvalidState(format!("not a {} session", role_name(role))));
        }
        check_need(&e.snap, need)?;
        e.cmd.send(cmd).map_err(|_| SessionError::InvalidState("the session has ended".into()))
    }

    pub(crate) fn viewer_cmd(&self, id: &str, need: Need, cmd: Cmd) -> Result<()> {
        self.send_cmd(id, Some(Role::Viewer), need, cmd)
    }

    pub(crate) fn any_cmd(&self, id: &str, need: Need, cmd: Cmd) -> Result<()> {
        self.send_cmd(id, None, need, cmd)
    }

    pub(crate) fn host_cmd(&self, id: &str, cmd: Cmd) -> Result<()> {
        self.send_cmd(id, Some(Role::Host), Need::Connected, cmd)
    }

    // ------------------------------------------------------------------ file transfer

    /// Store a transfer snapshot reported by a session task and emit it
    /// (under the lock, so stored state and event order agree). Updates to a
    /// transfer that already finished are dropped.
    pub(crate) fn transfer_update(&self, info: TransferInfo) {
        let mut st = self.lock();
        if let Some(e) = st.sessions.get_mut(&info.session_id)
            && e.transfers.record(&info)
        {
            self.emit(ServiceEvent::Transfer(info));
        }
    }

    pub(crate) fn send_files(&self, id: &str, paths: Vec<PathBuf>) -> Result<Vec<TransferInfo>> {
        // File-system calls happen before the lock is taken.
        let probes: Vec<(PathBuf, Probe)> = paths
            .into_iter()
            .map(|path| {
                let probe = probe(&path);
                (path, probe)
            })
            .collect();
        let mut st = self.lock();
        let e = st.sessions.get_mut(id).ok_or_else(|| SessionError::NotFound(id.to_string()))?;
        check_need(&e.snap, Need::FileTransfer)?;
        let role = e.snap.role;
        let (mut infos, mut jobs) = (Vec::new(), Vec::new());
        for (path, probe) in probes {
            let (state, reason, size) = match probe {
                Probe::File(size) => (TransferState::Waiting, None, size),
                Probe::Folder => (TransferState::Failed, Some(TransferReason::Folder), 0),
                Probe::Unreadable => (TransferState::Failed, Some(TransferReason::ReadFailed), 0),
            };
            let info = TransferInfo {
                session_id: id.to_string(),
                transfer_id: e.transfers.alloc(role)?,
                direction: TransferDirection::Send,
                name: send_name(&path),
                size,
                transferred: 0,
                state,
                reason,
                saved_path: None,
            };
            e.transfers.record(&info);
            self.emit(ServiceEvent::Transfer(info.clone()));
            if state == TransferState::Waiting {
                jobs.push(SendJob { info: info.clone(), path });
            }
            infos.push(info);
        }
        if !infos.is_empty() {
            info!(session = %id, files = jobs.len(), refused = infos.len() - jobs.len(), "sending files");
        }
        // Connected, so the task is still reading commands; if it is just
        // ending, `finish` fails these with `connection_lost`.
        if !jobs.is_empty() {
            let _ = e.cmd.send(Cmd::SendFiles(jobs));
        }
        Ok(infos)
    }

    pub(crate) fn cancel_transfer(&self, id: &str, transfer_id: TransferId) -> Result<()> {
        let st = self.lock();
        let e = st.sessions.get(id).ok_or_else(|| SessionError::NotFound(id.to_string()))?;
        let t = e
            .transfers
            .all
            .get(&transfer_id)
            .ok_or_else(|| SessionError::NotFound(format!("transfer {transfer_id} of session {id}")))?;
        if !t.state.is_finished() {
            let _ = e.cmd.send(Cmd::CancelTransfer(transfer_id));
        }
        Ok(())
    }

    pub(crate) fn received_file(&self, id: &str, transfer_id: TransferId) -> Option<PathBuf> {
        let st = self.lock();
        let t = st.sessions.get(id)?.transfers.all.get(&transfer_id)?;
        if t.direction == TransferDirection::Receive && t.state == TransferState::Done {
            t.saved_path.clone()
        } else {
            None
        }
    }

    pub(crate) fn respond_incoming(&self, request_id: &str, accept: bool, granted: Option<Permissions>) -> Result<()> {
        let tx = self
            .lock()
            .requests
            .remove(request_id)
            .ok_or_else(|| SessionError::NotFound(request_id.to_string()))?;
        let decision = if accept { Decision::Accept(granted) } else { Decision::Decline };
        tx.send(decision).map_err(|_| SessionError::NotFound(request_id.to_string()))
    }

    pub(crate) fn shutdown(&self) {
        {
            let mut st = self.lock();
            if !st.shut_down {
                info!("session service shutting down");
            }
            st.shut_down = true;
            for e in st.sessions.values().filter(|e| !e.snap.state.is_ended()) {
                let _ = e.cmd.send(Cmd::Disconnect);
            }
        }
        // Kill switch right away: session tasks release too, but may never
        // run again if the runtime is going down.
        self.backends.input.cancel_pending();
        self.rdv.shutdown();
    }
}

/// Why an incoming offer can't get a host session now, if it can't.
fn refuse_offer(st: &State, key: &[u8; 32]) -> Option<&'static str> {
    let live = st.sessions.values().filter(|e| e.snap.role == Role::Host && !e.snap.state.is_ended());
    let (mut connected, mut pre_auth, mut from_key) = (0usize, 0usize, 0usize);
    for e in live {
        if e.snap.state == SessionState::Connected {
            connected += 1;
        } else {
            pre_auth += 1;
            if e.offer_key.as_ref() == Some(key) {
                from_key += 1;
            }
        }
    }
    if from_key >= MAX_PRE_AUTH_PER_KEY {
        Some("this viewer already has pending sessions")
    } else if pre_auth >= MAX_PRE_AUTH_HOST_SESSIONS {
        Some("too many pending sessions")
    } else if connected >= MAX_CONNECTED_HOST_SESSIONS {
        Some("too many connected sessions")
    } else {
        None
    }
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Viewer => "viewer",
        Role::Host => "host",
    }
}

fn check_need(snap: &SessionSnapshot, need: Need) -> Result<()> {
    let state = snap.state;
    let ok = match need {
        Need::NotEnded => !state.is_ended(),
        Need::Connected => state == SessionState::Connected,
        Need::Authenticating => {
            state == SessionState::Authenticating
                && matches!(snap.reason_code, Some(ReasonCode::PasswordRequired | ReasonCode::WrongPassword))
        }
        Need::Clipboard => state == SessionState::Connected && snap.granted.is_some_and(|g| g.clipboard),
        Need::FileTransfer => state == SessionState::Connected && snap.granted.is_some_and(|g| g.file_transfer),
    };
    if ok {
        return Ok(());
    }
    let msg = match need {
        Need::NotEnded => "the session has ended".to_string(),
        Need::Connected => format!("the session is not connected ({state:?})"),
        Need::Authenticating => "no password was asked for".to_string(),
        Need::Clipboard if state != SessionState::Connected => format!("the session is not connected ({state:?})"),
        Need::Clipboard => "clipboard access is not granted".to_string(),
        Need::FileTransfer if state != SessionState::Connected => format!("the session is not connected ({state:?})"),
        Need::FileTransfer => "file transfer is not granted".to_string(),
    };
    Err(SessionError::InvalidState(msg))
}

fn server_error_text(code: ErrorCode, message: &str) -> String {
    match code {
        ErrorCode::IdConflict => "Another device is already online with this ID.".into(),
        ErrorCode::VersionMismatch => {
            "This version of KOOMPI Remote is not supported by the server. Please update.".into()
        }
        ErrorCode::BadSignature => "The server rejected this device's identity.".into(),
        _ => format!("Server error: {message}"),
    }
}

/// Drains the rendezvous events for as long as the service exists.
async fn rendezvous_loop(weak: Weak<Inner>, mut events: mpsc::Receiver<RendezvousEvent>) {
    while let Some(ev) = events.recv().await {
        let Some(inner) = weak.upgrade() else { break };
        match ev {
            RendezvousEvent::Status(status) => inner.emit(ServiceEvent::NetStatus(status)),
            RendezvousEvent::Incoming(offer) => inner.spawn_host(offer),
            RendezvousEvent::ServerError { code, message } => {
                warn!(?code, "rendezvous server error");
                inner.emit(ServiceEvent::ServerError { message: server_error_text(code, &message) });
            }
            other => tracing::debug!(?other, "unhandled rendezvous event"),
        }
    }
    tracing::debug!("rendezvous event loop ended");
}
