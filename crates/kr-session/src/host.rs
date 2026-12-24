//! Host session: secure channel → hello → auth (password / prompt) → stream.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use kr_net::{ChannelOptions, IncomingOffer, MAX_SESSION_MSG_LEN, NetError, SessionMsg, SessionReceiver};
use kr_proto::session::{AuthMode, AuthResult, CloseReason, RejectReason};
use tokio::sync::{Notify, broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;
use tracing::{Instrument, debug, info, warn};

use crate::guard::{PRE_AUTH_MAX_MSG, RateLimit, cap_chat, sanitize_peer};
use crate::service::{Decision, Inner};
use crate::session::{
    Cmd, Early, End, Outbox, channel_error, clear_reason, frame_bytes, intersect, interval, network_error, now_ms,
    outbox_overflow, peer_closed, random_u64, recv_clipboard, rtt_ms, serve_cmds_until, sleep_until_opt,
    spawn_writer,
};
use crate::transfer::{Transfers, is_file_msg};
use crate::viewer::kind;
use crate::{
    ClipboardData, DisplayInfo, FrameStream, HostPolicy, InjectError, InputEvent, PeerId, PeerInfo, Permissions,
    Quality, ReasonCode, Role, ServiceEvent, SessionError, SessionState, fingerprint_of, verify_password,
};

const HOUSEKEEPING: Duration = Duration::from_millis(250);
/// Capture errors that persist this long end the session.
const CAPTURE_GIVE_UP: Duration = Duration::from_secs(10);
const CAPTURE_RETRY: Duration = Duration::from_millis(100);
/// While Windows shows a UAC prompt or the lock screen; no limit on how long.
const BLOCKED_RETRY: Duration = Duration::from_millis(500);
/// Pings answered per second; more are ignored and don't keep the session alive.
const PINGS_PER_SEC: u32 = 4;
/// Display / quality switches (each restarts the capture) per second.
const SWITCHES_PER_SEC: u32 = 4;
/// Keyframe requests honoured per second.
const KEYFRAMES_PER_SEC: u32 = 4;

pub(crate) async fn run(inner: Arc<Inner>, id: String, offer: IncomingOffer, mut cmds: mpsc::UnboundedReceiver<Cmd>) {
    let span = tracing::info_span!("host", session = %id, peer = %offer.from);
    let end = session(&inner, &id, &offer, &mut cmds).instrument(span.clone()).await;
    span.in_scope(|| {
        info!(state = ?end.state, code = %end.reason.code, reason = %end.reason.text(Role::Host), "host session ended")
    });
    inner.finish(&id, end);
}

async fn session(
    inner: &Arc<Inner>,
    id: &str,
    offer: &IncomingOffer,
    cmds: &mut mpsc::UnboundedReceiver<Cmd>,
) -> End {
    let mut early = Early::default();
    // Small receive limit until the viewer is accepted.
    let options = ChannelOptions { max_message_len: PRE_AUTH_MAX_MSG };
    let channel =
        match serve_cmds_until(kr_net::open_host_channel_with(offer, &inner.identity, options), cmds, &mut early).await
        {
            Err(end) => return end,
            Ok(Err(e)) => {
                info!(error = %e, "secure channel failed");
                return channel_error(&e);
            }
            Ok(Ok(channel)) => channel,
        };
    debug!("secure channel up");
    let peer_key = channel.peer_public_key();
    inner.update(id, |s| {
        s.peer_key = Some(peer_key);
        s.peer_fingerprint = Some(fingerprint_of(&peer_key));
    });
    let (sender, receiver) = channel.split();
    let (out, writer) = spawn_writer(sender);
    let mut host = Host::new(inner, id, offer.from, peer_key, out, early);
    let end = host.run(receiver, writer, cmds).await;
    host.cleanup();
    end
}

/// What a viewer may be granted by the policy alone.
fn auth_mode(policy: &HostPolicy) -> AuthMode {
    if policy.password_hash.is_some() && !policy.always_ask {
        AuthMode::PasswordOrInteractive
    } else {
        AuthMode::Interactive
    }
}

fn error_text(e: &SessionError) -> String {
    match e {
        SessionError::Media(m) | SessionError::Input(m) => m.clone(),
        other => other.to_string(),
    }
}

/// Ending for a capture failure (tells the viewer why).
fn capture_failed(out: &Outbox, detail: String) -> End {
    out.send(SessionMsg::Close { reason: CloseReason::CaptureFailed });
    End::failed_detail(ReasonCode::CaptureFailed, detail)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Waiting for `ViewerHello`.
    Hello,
    /// `HostHello` sent, waiting for an acceptable `AuthRequest`.
    Auth,
    /// The local user is being asked.
    Prompting,
    Connected,
}

#[derive(Default)]
struct Counters {
    frames: AtomicU64,
    bytes: AtomicU64,
}

struct Host<'a> {
    inner: &'a Arc<Inner>,
    id: &'a str,
    peer_id: PeerId,
    /// The viewer's verified identity key (password throttling).
    peer_key: [u8; 32],
    out: Outbox,
    phase: Phase,
    phase_since: Instant,
    peer: Option<PeerInfo>,
    requested: Permissions,
    decision: Option<oneshot::Receiver<Decision>>,
    prompt_deadline: Option<tokio::time::Instant>,
    granted: Permissions,
    displays: Vec<DisplayInfo>,
    active: u32,
    quality: Quality,
    pump: Option<Pump>,
    /// Told once per pump, when its first frame has been sent.
    started: Arc<Notify>,
    clip_sync: bool,
    clip_rx: Option<broadcast::Receiver<ClipboardData>>,
    last_rx: Instant,
    latency: Option<u32>,
    sent: Arc<Counters>,
    last_sent: (u64, u64, Instant),
    pings: RateLimit,
    switches: RateLimit,
    keyframes: RateLimit,
    transfers: Transfers,
}

impl<'a> Host<'a> {
    fn new(inner: &'a Arc<Inner>, id: &'a str, peer_id: PeerId, peer_key: [u8; 32], out: Outbox, early: Early) -> Self {
        let second = Duration::from_secs(1);
        Self {
            inner,
            id,
            peer_id,
            peer_key,
            transfers: Transfers::new(inner, id, Role::Host, out.clone()),
            out,
            phase: Phase::Hello,
            phase_since: Instant::now(),
            peer: None,
            requested: Permissions::default(),
            decision: None,
            prompt_deadline: None,
            granted: Permissions::default(),
            displays: Vec::new(),
            active: 0,
            quality: Quality::Balanced,
            pump: None,
            started: Arc::default(),
            clip_sync: early.clip_sync.unwrap_or(true),
            clip_rx: None,
            last_rx: Instant::now(),
            latency: None,
            sent: Arc::default(),
            last_sent: (0, 0, Instant::now()),
            pings: RateLimit::new(PINGS_PER_SEC, second),
            switches: RateLimit::new(SWITCHES_PER_SEC, second),
            keyframes: RateLimit::new(KEYFRAMES_PER_SEC, second),
        }
    }

    async fn run(
        &mut self,
        mut rx: SessionReceiver,
        mut writer: JoinHandle<Result<(), NetError>>,
        cmds: &mut mpsc::UnboundedReceiver<Cmd>,
    ) -> End {
        let t = self.inner.tuning.clone();
        let mut ping = interval(t.ping_interval);
        let mut stats = interval(t.stats_interval);
        let mut tick = interval(HOUSEKEEPING.min(t.dead_after / 4));
        let mut writer_done = false;
        let out = self.out.clone();
        let started = self.started.clone();
        loop {
            // Accepted while handling the previous event: lift the pre-auth
            // size limit before the next message is read (race-free in kr-net).
            if self.connected() && rx.max_message_len() < MAX_SESSION_MSG_LEN {
                rx.set_max_message_len(MAX_SESSION_MSG_LEN);
            }
            tokio::select! {
                msg = rx.recv() => match msg {
                    Ok(Some(m)) => {
                        if matches!(m, SessionMsg::Ping { .. }) && !self.pings.allow() {
                            debug!("ping flood; ignoring");
                        } else {
                            self.last_rx = Instant::now();
                            if let Some(end) = self.on_msg(m).await {
                                return end;
                            }
                        }
                    }
                    Ok(None) => return self.peer_gone(End::failed(ReasonCode::ConnectionLost)),
                    Err(e) => {
                        let end = network_error(&e);
                        // A protocol violation (e.g. oversized pre-auth message)
                        // is not "the viewer left", whatever the phase.
                        if end.reason.code == ReasonCode::ProtocolError {
                            return end;
                        }
                        return self.peer_gone(end);
                    }
                },
                cmd = cmds.recv() => if let Some(end) = self.on_cmd(cmd) {
                    return end;
                },
                decision = recv_decision(&mut self.decision) => if let Some(end) = self.on_decision(decision) {
                    return end;
                },
                _ = sleep_until_opt(self.prompt_deadline) => return self.on_prompt_timeout(),
                detail = pump_end(&mut self.pump) => return capture_failed(&self.out, detail),
                () = started.notified() => self.refresh_displays(),
                data = recv_clipboard(&mut self.clip_rx) => if let Some(data) = data {
                    self.on_local_clipboard(data);
                },
                wake = self.transfers.next() => self.transfers.handle(wake),
                _ = ping.tick() => {
                    self.out.send(SessionMsg::Ping { nonce: random_u64(), sent_ms: now_ms() });
                },
                _ = stats.tick() => self.stats(),
                _ = tick.tick() => if let Some(end) = self.housekeeping() {
                    return end;
                },
                _ = out.overflowed() => return outbox_overflow(),
                res = &mut writer, if !writer_done => {
                    writer_done = true;
                    match res {
                        Ok(Ok(())) => {}
                        Ok(Err(e)) => return network_error(&e),
                        Err(_) => return End::failed(ReasonCode::ConnectionLost),
                    }
                }
            }
        }
    }

    /// Runs on every exit path.
    fn cleanup(&mut self) {
        if self.decision.take().is_some() {
            self.inner.take_request(self.id);
            self.inner.emit(ServiceEvent::IncomingCancelled { request_id: self.id.to_string() });
        }
        self.prompt_deadline = None;
        // Unfinished transfers fail with `connection_lost`; `.part` files go.
        self.transfers.end();
        if self.phase == Phase::Connected && self.granted.control_input {
            // Kill switch: drop whatever this viewer still has queued.
            self.inner.backends.input.cancel_pending();
        }
        self.pump = None;
        self.clip_rx = None;
    }

    fn set_phase(&mut self, phase: Phase) {
        self.phase = phase;
        self.phase_since = Instant::now();
    }

    fn connected(&self) -> bool {
        self.phase == Phase::Connected
    }

    fn clipboard_active(&self) -> bool {
        self.connected() && self.clip_sync && self.granted.clipboard
    }

    fn refresh_clipboard(&mut self) {
        if self.clipboard_active() {
            if self.clip_rx.is_none() {
                self.clip_rx = Some(self.inner.backends.clipboard.subscribe());
            }
        } else {
            self.clip_rx = None;
        }
    }

    /// The viewer went away (EOF / error); `connected` is the ending once connected.
    fn peer_gone(&mut self, connected: End) -> End {
        match self.phase {
            Phase::Prompting => End::closed(ReasonCode::ViewerCancelled),
            Phase::Connected => connected,
            _ => End::closed(ReasonCode::ViewerLeft),
        }
    }

    // ------------------------------------------------------------------ peer messages

    async fn on_msg(&mut self, msg: SessionMsg) -> Option<End> {
        match msg {
            SessionMsg::Ping { nonce, sent_ms } => {
                self.out.send(SessionMsg::Pong { nonce, sent_ms });
            }
            SessionMsg::Pong { sent_ms, .. } => {
                if let Some(rtt) = rtt_ms(sent_ms) {
                    self.latency = Some(rtt);
                }
            }
            SessionMsg::Close { reason } => return Some(self.peer_gone(peer_closed(reason))),
            SessionMsg::ViewerHello(info) if self.phase == Phase::Hello => self.on_viewer_hello(info),
            SessionMsg::AuthRequest { password, requested } if self.phase == Phase::Auth => {
                return self.on_auth_request(password, requested).await;
            }
            msg if self.connected() => return self.on_connected_msg(msg),
            // Never act on Input/Clipboard/... before the viewer is accepted.
            other => debug!(msg = kind(&other), phase = ?self.phase, "ignoring message"),
        }
        None
    }

    fn on_viewer_hello(&mut self, info: PeerInfo) {
        let mode = auth_mode(&self.inner.policy());
        debug!(?mode, "viewer hello");
        self.set_phase(Phase::Auth);
        let info = sanitize_peer(info);
        let (name, os) = (info.display_name.clone(), info.os.clone());
        self.peer = Some(info);
        self.inner.update(self.id, |s| {
            s.peer_name = Some(name);
            s.peer_os = Some(os);
            s.state = SessionState::Authenticating;
            clear_reason(s);
        });
        self.out.send(SessionMsg::HostHello { info: self.inner.local_info(), auth: mode });
    }

    async fn on_auth_request(&mut self, password: Option<String>, requested: Permissions) -> Option<End> {
        self.requested = requested;
        let policy = self.inner.policy();
        if !policy.accept_incoming {
            info!("incoming connections are turned off; rejecting");
            self.out.send(SessionMsg::AuthResult(AuthResult::Rejected { reason: RejectReason::HostBusy }));
            return Some(End::failed(ReasonCode::IncomingDisabled));
        }
        match (policy.password_hash, password) {
            (Some(hash), Some(password)) if !policy.always_ask => {
                // Locked: refuse before spending argon2 time on the guess.
                if self.inner.auth_locked_until(&self.peer_key).is_some() {
                    info!("password authentication is locked for this viewer; refusing");
                    return Some(self.too_many_attempts());
                }
                let ok = {
                    let _slot = self.inner.password_check_slot().await;
                    tokio::task::spawn_blocking(move || verify_password(&password, &hash)).await.unwrap_or(false)
                };
                if ok {
                    // A concurrent session of the same key may have locked it meanwhile.
                    if self.inner.auth_locked_until(&self.peer_key).is_some() {
                        return Some(self.too_many_attempts());
                    }
                    info!("password accepted");
                    self.inner.auth_succeeded(&self.peer_key);
                    return self.accept(intersect(policy.default_permissions, requested));
                }
                let name = self.peer.as_ref().map(|p| p.display_name.clone());
                let failure = self.inner.auth_failed(self.peer_key, self.peer_id, name);
                if failure.locked_until.is_some() {
                    return Some(self.too_many_attempts());
                }
                self.out.send(SessionMsg::AuthResult(AuthResult::Rejected { reason: RejectReason::WrongPassword }));
                None
            }
            _ => {
                self.prompt();
                None
            }
        }
    }

    fn too_many_attempts(&self) -> End {
        self.out.send(SessionMsg::AuthResult(AuthResult::Rejected { reason: RejectReason::TooManyAttempts }));
        End::failed(ReasonCode::TooManyAttempts)
    }

    fn prompt(&mut self) {
        let peer = self.peer.clone().unwrap_or_else(|| PeerInfo {
            display_name: String::new(),
            os: String::new(),
            app_version: String::new(),
        });
        let timeout = self.inner.tuning.incoming_timeout;
        self.decision = Some(self.inner.register_request(self.id));
        self.prompt_deadline = Some(tokio::time::Instant::now() + timeout);
        self.set_phase(Phase::Prompting);
        self.inner.update(self.id, |s| {
            s.state = SessionState::AwaitingAccept;
            clear_reason(s);
        });
        info!("asking the local user");
        self.inner.emit(ServiceEvent::IncomingRequest {
            request_id: self.id.to_string(),
            peer_id: self.peer_id,
            peer,
            requested: self.requested,
            expires_ms: now_ms().saturating_add(u64::try_from(timeout.as_millis()).unwrap_or(u64::MAX)),
        });
    }

    fn on_decision(&mut self, decision: Option<Decision>) -> Option<End> {
        self.prompt_deadline = None;
        match decision {
            Some(Decision::Accept(granted)) => {
                info!("accepted by the local user");
                let base = granted.unwrap_or_else(|| self.inner.policy().default_permissions);
                self.accept(intersect(base, self.requested))
            }
            Some(Decision::Decline) | None => {
                info!("declined by the local user");
                self.out.send(SessionMsg::AuthResult(AuthResult::Rejected { reason: RejectReason::DeclinedByUser }));
                Some(End::closed(ReasonCode::DeclinedByMe))
            }
        }
    }

    fn on_prompt_timeout(&mut self) -> End {
        info!("nobody answered the prompt");
        self.prompt_deadline = None;
        self.decision = None;
        self.inner.take_request(self.id);
        self.out.send(SessionMsg::AuthResult(AuthResult::Rejected { reason: RejectReason::Timeout }));
        self.inner.emit(ServiceEvent::IncomingCancelled { request_id: self.id.to_string() });
        End::failed(ReasonCode::AcceptTimeout)
    }

    fn accept(&mut self, granted: Permissions) -> Option<End> {
        self.decision = None;
        self.prompt_deadline = None;
        self.inner.take_request(self.id);
        self.granted = granted;
        self.transfers.set_allowed(granted.file_transfer);
        self.quality = self.inner.policy().default_quality;
        self.set_phase(Phase::Connected);
        self.last_sent = (0, 0, Instant::now());
        self.inner.update(self.id, |s| {
            s.state = SessionState::Connected;
            clear_reason(s);
            s.granted = Some(granted);
        });
        self.out.send(SessionMsg::AuthResult(AuthResult::Accepted { granted }));
        info!(?granted, "host session connected");
        if granted.view
            && let Err(detail) = self.start_video()
        {
            warn!(%detail, "cannot share the screen");
            return Some(capture_failed(&self.out, detail));
        }
        self.refresh_clipboard();
        None
    }

    fn start_video(&mut self) -> Result<(), String> {
        let screen = &self.inner.backends.screen;
        let displays = screen.displays().map_err(|e| format!("Can't share the screen: {}", error_text(&e)))?;
        if self.active as usize >= displays.len() {
            self.active = 0;
        }
        self.displays = displays;
        self.out.send(SessionMsg::DisplayList { displays: self.displays.clone(), active: self.active });
        let stream = screen
            .start(self.active, self.quality)
            .map_err(|e| format!("Can't share the screen: {}", error_text(&e)))?;
        self.pump = Some(Pump::spawn(
            stream,
            self.out.clone(),
            self.inner.tuning.max_frames_in_flight,
            self.sent.clone(),
            self.started.clone(),
        ));
        Ok(())
    }

    fn on_connected_msg(&mut self, msg: SessionMsg) -> Option<End> {
        match msg {
            SessionMsg::FrameAck { seq } => self.pump_ctl(PumpCtl::Ack(seq)),
            SessionMsg::RequestKeyframe => {
                if self.keyframes.allow() {
                    self.pump_ctl(PumpCtl::Keyframe);
                }
            }
            SessionMsg::SetQuality(q) => {
                if self.switches.allow() {
                    debug!(?q, "viewer changed quality");
                    self.quality = q;
                    self.pump_ctl(PumpCtl::Quality(q));
                } else {
                    debug!("quality switch rate-limited");
                }
            }
            SessionMsg::SelectDisplay { index } => {
                if !self.granted.view {
                    debug!("display switch ignored: view not granted");
                } else if self.switches.allow() {
                    self.select_display(index);
                } else {
                    debug!("display switch rate-limited");
                }
            }
            SessionMsg::Input(ev) => return self.on_input(ev),
            SessionMsg::Clipboard(ClipboardData::Text(text)) => {
                if !self.clipboard_active() {
                    debug!("viewer clipboard ignored (not granted or sync off)");
                } else if let Err(e) = self.inner.backends.clipboard.set(ClipboardData::Text(text.clone())) {
                    debug!(error = %e, len = text.len(), "viewer clipboard not applied");
                } else {
                    self.inner.emit(ServiceEvent::Clipboard { session_id: self.id.to_string(), text });
                }
            }
            SessionMsg::Chat { text } => self.inner.emit(ServiceEvent::Chat {
                session_id: self.id.to_string(),
                from_me: false,
                text: cap_chat(text),
                ts_ms: now_ms(),
            }),
            msg if is_file_msg(&msg) => self.transfers.on_msg(msg),
            other => debug!(msg = kind(&other), "ignoring message"),
        }
        None
    }

    fn pump_ctl(&self, ctl: PumpCtl) {
        if let Some(p) = &self.pump {
            let _ = p.ctl.send(ctl);
        }
    }

    fn select_display(&mut self, index: u32) {
        match self.inner.backends.screen.displays() {
            Ok(displays) => self.displays = displays,
            Err(e) => warn!(error = %e, "cannot list displays"),
        }
        if (index as usize) < self.displays.len() {
            debug!(index, "viewer selected display");
            self.active = index;
            self.pump_ctl(PumpCtl::Display(index));
        } else {
            debug!(index, "viewer selected a display that does not exist");
        }
        // Tell the viewer what is (now) being streamed either way.
        self.out.send(SessionMsg::DisplayList { displays: self.displays.clone(), active: self.active });
    }

    /// The picture has started. On Wayland only now is it known which screens the
    /// user shares and how big they are; elsewhere the list hasn't changed.
    fn refresh_displays(&mut self) {
        match self.inner.backends.screen.displays() {
            Ok(displays) if displays != self.displays => {
                debug!(displays = displays.len(), "the shared screens are known now");
                self.displays = displays;
                self.out.send(SessionMsg::DisplayList { displays: self.displays.clone(), active: self.active });
            }
            Ok(_) => {}
            Err(e) => warn!(error = %e, "cannot list displays"),
        }
    }

    fn on_input(&self, ev: InputEvent) -> Option<End> {
        if !self.granted.control_input {
            debug!("input dropped: control not granted");
            return None;
        }
        let input = &self.inner.backends.input;
        match ev {
            InputEvent::ReleaseAll => input.release_all(),
            ev => match input.try_inject(self.active, ev) {
                Ok(()) => {}
                Err(InjectError::QueueFull) => {
                    warn!("viewer floods input faster than it can be injected; ending the session");
                    input.cancel_pending();
                    self.out.send(SessionMsg::Close { reason: CloseReason::ProtocolError });
                    return Some(End::failed_detail(
                        ReasonCode::ProtocolError,
                        "The viewer sent input faster than it can be applied.",
                    ));
                }
                Err(InjectError::Unavailable(e)) => debug!(error = %e, "input dropped"),
            },
        }
        None
    }

    fn on_local_clipboard(&mut self, data: ClipboardData) {
        if !self.clipboard_active() {
            return;
        }
        match data {
            ClipboardData::Text(text) => {
                debug!(len = text.len(), "sending local clipboard");
                self.out.send(SessionMsg::Clipboard(ClipboardData::Text(text)));
            }
            ClipboardData::ImagePng(_) => debug!("clipboard images are not synced"),
        }
    }

    // ------------------------------------------------------------------ API commands

    fn on_cmd(&mut self, cmd: Option<Cmd>) -> Option<End> {
        match cmd {
            None | Some(Cmd::Disconnect) => {
                self.out.send(SessionMsg::Close { reason: CloseReason::HostEnded });
                return Some(End::closed(ReasonCode::EndedByMe));
            }
            Some(Cmd::Permissions(p)) if self.connected() => return self.update_permissions(p),
            Some(Cmd::Chat(text)) if self.connected() => {
                let text = cap_chat(text);
                self.out.send(SessionMsg::Chat { text: text.clone() });
                self.inner.emit(ServiceEvent::Chat {
                    session_id: self.id.to_string(),
                    from_me: true,
                    text,
                    ts_ms: now_ms(),
                });
            }
            Some(Cmd::ClipboardText(text)) if self.connected() && self.granted.clipboard => {
                self.out.send(SessionMsg::Clipboard(ClipboardData::Text(text)));
            }
            Some(Cmd::ClipboardSync(on)) => {
                self.clip_sync = on;
                self.refresh_clipboard();
            }
            Some(Cmd::SendFiles(jobs)) => self.transfers.queue(jobs),
            Some(Cmd::CancelTransfer(id)) => self.transfers.cancel(id),
            Some(_) => {}
        }
        None
    }

    fn update_permissions(&mut self, p: Permissions) -> Option<End> {
        let p = intersect(p, self.requested);
        let old = self.granted;
        if p == old {
            return None;
        }
        info!(granted = ?p, "permissions changed");
        self.granted = p;
        if old.control_input && !p.control_input {
            // Kill switch first: nothing queued may run after the revoke.
            self.inner.backends.input.cancel_pending();
        }
        // Revoking file transfer cancels every transfer (`not_allowed`).
        self.transfers.set_allowed(p.file_transfer);
        self.out.send(SessionMsg::PermissionsChanged(p));
        if !p.view {
            self.pump = None;
        } else if self.pump.is_none()
            && let Err(detail) = self.start_video()
        {
            return Some(capture_failed(&self.out, detail));
        }
        self.refresh_clipboard();
        self.inner.update(self.id, |s| s.granted = Some(p));
        None
    }

    // ------------------------------------------------------------------ timers

    fn stats(&mut self) {
        if !self.connected() {
            return;
        }
        let frames = self.sent.frames.load(Ordering::Relaxed);
        let bytes = self.sent.bytes.load(Ordering::Relaxed);
        let (f0, b0, since) = self.last_sent;
        let secs = since.elapsed().as_secs_f64().max(1e-3);
        self.last_sent = (frames, bytes, Instant::now());
        self.inner.emit(ServiceEvent::Stats {
            session_id: self.id.to_string(),
            fps: (frames.saturating_sub(f0) as f64 / secs) as f32,
            kbps: (bytes.saturating_sub(b0) as f64 * 8.0 / 1000.0 / secs) as f32,
            latency_ms: self.latency,
        });
    }

    fn housekeeping(&mut self) -> Option<End> {
        let t = &self.inner.tuning;
        if self.last_rx.elapsed() > t.dead_after {
            info!("viewer silent for too long");
            self.out.send(SessionMsg::Close { reason: CloseReason::Timeout });
            return Some(match self.phase {
                Phase::Connected => End::failed(ReasonCode::TimedOut),
                _ => End::closed_detail(ReasonCode::ViewerLeft, "The viewer stopped responding."),
            });
        }
        let in_phase = self.phase_since.elapsed();
        match self.phase {
            Phase::Hello if in_phase > t.handshake_timeout => {
                Some(End::failed_detail(ReasonCode::HandshakeTimeout, "The viewer did not identify itself in time."))
            }
            Phase::Auth if in_phase > t.auth_timeout => {
                self.out.send(SessionMsg::AuthResult(AuthResult::Rejected { reason: RejectReason::AuthTimeout }));
                Some(End::failed_detail(ReasonCode::TimedOut, "The viewer did not authenticate in time."))
            }
            _ => None,
        }
    }
}

async fn recv_decision(slot: &mut Option<oneshot::Receiver<Decision>>) -> Option<Decision> {
    let Some(rx) = slot.as_mut() else {
        return std::future::pending().await;
    };
    let decision = rx.await.ok();
    *slot = None;
    decision
}

async fn pump_end(slot: &mut Option<Pump>) -> String {
    let Some(pump) = slot.as_mut() else {
        return std::future::pending().await;
    };
    let res = (&mut pump.task).await;
    *slot = None;
    res.unwrap_or_else(|_| "The screen capture stopped unexpectedly.".into())
}

// ------------------------------------------------------------------ video pump

enum PumpCtl {
    Ack(u64),
    Keyframe,
    Quality(Quality),
    Display(u32),
}

/// Pulls frames from the capture stream while fewer than `max_in_flight`
/// frames are unacknowledged. Dropping it stops the capture.
struct Pump {
    ctl: mpsc::UnboundedSender<PumpCtl>,
    /// Resolves (with the reason) only if the capture stream ends on its own.
    task: JoinHandle<String>,
}

impl Drop for Pump {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Pump {
    fn spawn(
        stream: Box<dyn FrameStream>,
        out: Outbox,
        max_in_flight: usize,
        sent: Arc<Counters>,
        started: Arc<Notify>,
    ) -> Self {
        let (ctl, rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(pump(stream, out, rx, max_in_flight.max(1), sent, started).in_current_span());
        Self { ctl, task }
    }
}

async fn pump(
    mut stream: Box<dyn FrameStream>,
    out: Outbox,
    mut ctl: mpsc::UnboundedReceiver<PumpCtl>,
    max_in_flight: usize,
    sent: Arc<Counters>,
    started: Arc<Notify>,
) -> String {
    let mut first = true;
    let mut in_flight: VecDeque<u64> = VecDeque::with_capacity(max_in_flight);
    let mut failing_since: Option<tokio::time::Instant> = None;
    let mut blocked = false;
    loop {
        let room = in_flight.len() < max_in_flight;
        tokio::select! {
            biased;
            c = ctl.recv() => match c {
                // The session dropped us; it aborts the task anyway.
                None => return std::future::pending().await,
                Some(PumpCtl::Ack(seq)) => {
                    // Acks arrive in order: acking `seq` also settles anything older.
                    if let Some(pos) = in_flight.iter().position(|s| *s == seq) {
                        in_flight.drain(..=pos);
                    }
                }
                Some(PumpCtl::Keyframe) => stream.request_keyframe(),
                Some(PumpCtl::Quality(q)) => stream.set_quality(q),
                Some(PumpCtl::Display(i)) => {
                    if let Err(e) = stream.select_display(i) {
                        warn!(error = %e, "cannot switch display");
                    }
                }
            },
            res = stream.next_frame(), if room => match res {
                Ok(Some(frame)) => {
                    failing_since = None;
                    if std::mem::take(&mut blocked) {
                        info!("the screen can be captured again");
                    }
                    sent.frames.fetch_add(1, Ordering::Relaxed);
                    sent.bytes.fetch_add(frame_bytes(&frame), Ordering::Relaxed);
                    in_flight.push_back(frame.seq);
                    if !out.send(SessionMsg::VideoFrame(frame)) {
                        // Writer gone or send queue full: the session ends for
                        // that reason (not as a capture failure); wait to be dropped.
                        return std::future::pending().await;
                    }
                    if std::mem::take(&mut first) {
                        started.notify_one();
                    }
                }
                Err(SessionError::Refused(why)) => return why,
                Ok(None) => return "The screen capture stopped.".into(),
                Err(SessionError::ScreenBlocked) => {
                    failing_since = None;
                    if !std::mem::replace(&mut blocked, true) {
                        info!("Windows shows a prompt or the lock screen; waiting for it to close");
                    }
                    tokio::time::sleep(BLOCKED_RETRY).await;
                }
                Err(e) => {
                    let since = *failing_since.get_or_insert_with(tokio::time::Instant::now);
                    if since.elapsed() > CAPTURE_GIVE_UP {
                        return format!("Screen capture failed: {}", error_text(&e));
                    }
                    debug!(error = %e, "transient capture error");
                    tokio::time::sleep(CAPTURE_RETRY).await;
                }
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use futures::future::BoxFuture;
    use kr_proto::session::{VideoCodec, VideoFrame};

    use super::*;

    /// Fails with `error()` until `until`, then delivers one frame.
    struct Failing {
        until: tokio::time::Instant,
        error: fn() -> SessionError,
        sent: bool,
    }

    impl FrameStream for Failing {
        fn next_frame(&mut self) -> BoxFuture<'_, crate::Result<Option<VideoFrame>>> {
            Box::pin(async move {
                if tokio::time::Instant::now() < self.until {
                    return Err((self.error)());
                }
                if std::mem::replace(&mut self.sent, true) {
                    return std::future::pending().await;
                }
                Ok(Some(VideoFrame {
                    seq: 1,
                    display: 0,
                    width: 64,
                    height: 64,
                    codec: VideoCodec::Jpeg,
                    keyframe: true,
                    captured_ms: 0,
                    rects: Vec::new(),
                    cursor: None,
                    cursor_in_frame: false,
                }))
            })
        }
        fn request_keyframe(&self) {}
        fn set_quality(&self, _quality: Quality) {}
        fn select_display(&self, _index: u32) -> crate::Result<()> {
            Ok(())
        }
    }

    /// Runs the pump for `run` of (paused) time: how it ended, and the frames sent.
    async fn pump_for(run: Duration, fails_for: Duration, error: fn() -> SessionError) -> (Option<String>, u64) {
        let stream = Failing { until: tokio::time::Instant::now() + fails_for, error, sent: false };
        let (out, _rx) = Outbox::detached();
        let (_ctl, ctl_rx) = mpsc::unbounded_channel();
        let sent = Arc::new(Counters::default());
        let end = tokio::time::timeout(run, pump(Box::new(stream), out, ctl_rx, 2, sent.clone(), Arc::default())).await.ok();
        (end, sent.frames.load(Ordering::Relaxed))
    }

    #[tokio::test(start_paused = true)]
    async fn a_windows_prompt_pauses_the_picture_but_never_ends_the_session() {
        let hour = Duration::from_secs(3600);
        let (end, frames) = pump_for(hour * 2, hour, || SessionError::ScreenBlocked).await;
        assert_eq!((end, frames), (None, 1), "the picture comes back after an hour");
    }

    #[tokio::test(start_paused = true)]
    async fn a_refusal_ends_the_session_at_once_in_its_own_words() {
        let hour = Duration::from_secs(3600);
        let (end, frames) = pump_for(Duration::from_secs(1), hour, || SessionError::Refused("No.".into())).await;
        assert_eq!((end.as_deref(), frames), (Some("No."), 0));
    }

    #[tokio::test(start_paused = true)]
    async fn a_broken_capture_still_ends_the_session() {
        let hour = Duration::from_secs(3600);
        let (end, frames) = pump_for(hour, hour, || SessionError::Media("gone".into())).await;
        assert_eq!((end.as_deref(), frames), (Some("Screen capture failed: gone"), 0));
    }
}
