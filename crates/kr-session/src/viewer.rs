//! Viewer session: rendezvous connect → (key pin check) → secure channel →
//! hello/auth → stream.

use std::panic::AssertUnwindSafe;
use std::sync::Arc;
use std::time::{Duration, Instant};

use kr_net::{ChannelOptions, MAX_SESSION_MSG_LEN, NetError, SessionMsg, SessionReceiver};
use kr_proto::session::{AuthMode, AuthResult, CloseReason, PeerInfo, RejectReason};
use tokio::sync::{broadcast, mpsc};
use tokio::task::JoinHandle;
use tracing::{Instrument, debug, info, warn};

use crate::guard::{
    MAX_BAD_FRAMES, PRE_AUTH_MAX_MSG, RateLimit, cap_chat, sanitize_displays, sanitize_peer, validate_frame,
};
use crate::service::Inner;
use crate::session::{
    Cmd, Early, End, Outbox, RateMeter, Reason, channel_error, clear_reason, connect_error, frame_bytes, intersect,
    interval, network_error, now_ms, outbox_overflow, peer_closed, random_u64, recv_clipboard, rejected, rtt_ms,
    serve_cmds_until, spawn_writer,
};
use crate::transfer::{Transfers, is_file_msg};
use crate::{
    ClipboardData, ConnectOptions, DEFAULT_REQUESTED, PeerId, Permissions, ReasonCode, Role, ServiceEvent,
    SessionState, VideoFrame, VideoSink, fingerprint_of,
};

/// Granularity of timeout checks.
const HOUSEKEEPING: Duration = Duration::from_millis(250);
/// Pings answered per second; more are ignored and don't keep the session alive.
const PINGS_PER_SEC: u32 = 4;

pub(crate) async fn run(
    inner: Arc<Inner>,
    id: String,
    target: PeerId,
    options: ConnectOptions,
    mut cmds: mpsc::UnboundedReceiver<Cmd>,
) {
    let span = tracing::info_span!("viewer", session = %id, peer = %target);
    let end = session(&inner, &id, target, options, &mut cmds).instrument(span.clone()).await;
    span.in_scope(|| {
        info!(state = ?end.state, code = %end.reason.code, reason = %end.reason.text(Role::Viewer), "viewer session ended")
    });
    inner.finish(&id, end);
}

async fn session(
    inner: &Arc<Inner>,
    id: &str,
    target: PeerId,
    options: ConnectOptions,
    cmds: &mut mpsc::UnboundedReceiver<Cmd>,
) -> End {
    let ConnectOptions { password, expected_key, requested } = options;
    let mut early = Early { password, ..Early::default() };
    let offer = match serve_cmds_until(inner.rdv.connect(target), cmds, &mut early).await {
        Err(end) => return end,
        Ok(Err(e)) => {
            info!(error = %e, "connect failed");
            return connect_error(&e);
        }
        Ok(Ok(offer)) => offer,
    };
    // Key pinning: refuse before dialling the relay or sending anything.
    if let Some(expected) = expected_key
        && offer.target_public_key != expected
    {
        warn!(
            expected = %fingerprint_of(&expected),
            reported = %fingerprint_of(&offer.target_public_key),
            "the device's identity key changed; not connecting"
        );
        return End::failed(ReasonCode::IdentityChanged);
    }
    // Small receive limit until the host has accepted us.
    let channel_options = ChannelOptions { max_message_len: PRE_AUTH_MAX_MSG };
    let open = kr_net::open_viewer_channel_with(&offer, &inner.identity, channel_options);
    let channel = match serve_cmds_until(open, cmds, &mut early).await {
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
    let requested = requested.unwrap_or(DEFAULT_REQUESTED);
    Viewer::new(inner, id, out, early, requested).run(receiver, writer, cmds).await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// Waiting for `HostHello`.
    Hello,
    /// Waiting for the user to (re)enter the password.
    NeedPassword,
    /// `AuthRequest` sent, waiting for `AuthResult`.
    AwaitAnswer,
    Connected,
}

struct Viewer<'a> {
    inner: &'a Arc<Inner>,
    id: &'a str,
    out: Outbox,
    phase: Phase,
    phase_since: Instant,
    password: Option<String>,
    failures: u32,
    /// What we asked for; grants are always intersected with it.
    requested: Permissions,
    sink: Option<VideoSink>,
    clip_sync: bool,
    clip_rx: Option<broadcast::Receiver<ClipboardData>>,
    granted: Option<Permissions>,
    last_rx: Instant,
    meter: RateMeter,
    latency: Option<u32>,
    /// Consecutive invalid frames.
    bad_frames: u32,
    pings: RateLimit,
    transfers: Transfers,
}

impl<'a> Viewer<'a> {
    fn new(inner: &'a Arc<Inner>, id: &'a str, out: Outbox, early: Early, requested: Permissions) -> Self {
        Self {
            inner,
            id,
            transfers: Transfers::new(inner, id, Role::Viewer, out.clone()),
            out,
            phase: Phase::Hello,
            phase_since: Instant::now(),
            password: early.password,
            failures: 0,
            requested,
            sink: early.sink,
            clip_sync: early.clip_sync.unwrap_or(true),
            clip_rx: None,
            granted: None,
            last_rx: Instant::now(),
            meter: RateMeter::new(),
            latency: None,
            bad_frames: 0,
            pings: RateLimit::new(PINGS_PER_SEC, Duration::from_secs(1)),
        }
    }

    async fn run(
        mut self,
        rx: SessionReceiver,
        writer: JoinHandle<Result<(), NetError>>,
        cmds: &mut mpsc::UnboundedReceiver<Cmd>,
    ) -> End {
        let end = self.run_loop(rx, writer, cmds).await;
        // Unfinished transfers fail with `connection_lost`; `.part` files go.
        self.transfers.end();
        end
    }

    async fn run_loop(
        &mut self,
        mut rx: SessionReceiver,
        mut writer: JoinHandle<Result<(), NetError>>,
        cmds: &mut mpsc::UnboundedReceiver<Cmd>,
    ) -> End {
        let t = self.inner.tuning.clone();
        self.out.send(SessionMsg::ViewerHello(self.inner.local_info()));
        let mut ping = interval(t.ping_interval);
        let mut stats = interval(t.stats_interval);
        let mut tick = interval(HOUSEKEEPING.min(t.dead_after / 4));
        let mut writer_done = false;
        let out = self.out.clone();
        // Measure latency early (shown as soon as the session connects).
        self.ping();
        loop {
            // Accepted while handling the previous message: lift the pre-auth
            // size limit before the next one is read (race-free in kr-net).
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
                            if let Some(end) = self.on_msg(m) {
                                return end;
                            }
                        }
                    }
                    Ok(None) => return End::failed(ReasonCode::ConnectionLost),
                    Err(e) => return network_error(&e),
                },
                cmd = cmds.recv() => if let Some(end) = self.on_cmd(cmd) {
                    return end;
                },
                data = recv_clipboard(&mut self.clip_rx) => if let Some(data) = data {
                    self.on_local_clipboard(data);
                },
                wake = self.transfers.next() => self.transfers.handle(wake),
                _ = ping.tick() => self.ping(),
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

    fn set_phase(&mut self, phase: Phase, state: SessionState, reason: Option<Reason>) {
        self.phase = phase;
        self.phase_since = Instant::now();
        self.inner.update(self.id, |s| {
            s.state = state;
            match reason {
                Some(r) => r.apply(s),
                None => clear_reason(s),
            }
        });
    }

    fn emit(&self, ev: ServiceEvent) {
        self.inner.emit(ev);
    }

    fn connected(&self) -> bool {
        self.phase == Phase::Connected
    }

    fn granted(&self) -> Permissions {
        self.granted.unwrap_or_default()
    }

    /// What the host grants, never more than we asked for (a malicious host
    /// can't switch on, say, clipboard sync we did not request).
    fn set_granted(&mut self, from_host: Permissions) -> Permissions {
        let granted = intersect(from_host, self.requested);
        if granted != from_host {
            debug!(?from_host, ?granted, "host granted more than requested; ignoring the extra");
        }
        self.granted = Some(granted);
        granted
    }

    fn clipboard_active(&self) -> bool {
        self.connected() && self.clip_sync && self.granted().clipboard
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

    fn ping(&self) {
        self.out.send(SessionMsg::Ping { nonce: random_u64(), sent_ms: now_ms() });
    }

    // ------------------------------------------------------------------ peer messages

    fn on_msg(&mut self, msg: SessionMsg) -> Option<End> {
        match msg {
            SessionMsg::Ping { nonce, sent_ms } => {
                self.out.send(SessionMsg::Pong { nonce, sent_ms });
            }
            SessionMsg::Pong { sent_ms, .. } => {
                if let Some(rtt) = rtt_ms(sent_ms) {
                    self.latency = Some(rtt);
                }
            }
            SessionMsg::Close { reason } => return Some(peer_closed(reason)),
            SessionMsg::HostHello { info, auth } if self.phase == Phase::Hello => self.on_host_hello(info, auth),
            // Also while the password dialog is open: the host may give up (timeout).
            SessionMsg::AuthResult(result) if matches!(self.phase, Phase::AwaitAnswer | Phase::NeedPassword) => {
                return self.on_auth_result(result);
            }
            msg if self.connected() => return self.on_connected_msg(msg),
            other => debug!(msg = kind(&other), phase = ?self.phase, "ignoring message"),
        }
        None
    }

    fn on_host_hello(&mut self, info: PeerInfo, auth: AuthMode) {
        debug!(?auth, "host hello");
        let info = sanitize_peer(info);
        self.inner.update(self.id, |s| {
            s.peer_name = Some(info.display_name);
            s.peer_os = Some(info.os);
        });
        match (auth, self.password.take()) {
            // The host does not check passwords: don't reveal ours.
            (AuthMode::Interactive, _) => self.send_auth(None),
            (AuthMode::Password | AuthMode::PasswordOrInteractive, Some(pw)) => self.send_auth(Some(pw)),
            (AuthMode::PasswordOrInteractive, None) => self.send_auth(None),
            (AuthMode::Password, None) => {
                let reason = Reason::new(ReasonCode::PasswordRequired);
                self.set_phase(Phase::NeedPassword, SessionState::Authenticating, Some(reason))
            }
        }
    }

    fn send_auth(&mut self, password: Option<String>) {
        // With a password: "authenticating" with no reason = check in progress.
        let state = if password.is_some() { SessionState::Authenticating } else { SessionState::AwaitingAccept };
        // State first, so the snapshot never lags behind what the host already sees.
        self.set_phase(Phase::AwaitAnswer, state, None);
        self.out.send(SessionMsg::AuthRequest { password, requested: self.requested });
    }

    fn on_auth_result(&mut self, result: AuthResult) -> Option<End> {
        match result {
            AuthResult::Accepted { granted } => {
                let granted = self.set_granted(granted);
                info!(?granted, "connected");
                self.phase = Phase::Connected;
                self.phase_since = Instant::now();
                self.meter = RateMeter::new();
                self.inner.update(self.id, |s| {
                    s.state = SessionState::Connected;
                    clear_reason(s);
                    s.granted = Some(granted);
                });
                self.transfers.set_allowed(granted.file_transfer);
                self.refresh_clipboard();
                None
            }
            AuthResult::Rejected { reason: RejectReason::WrongPassword } => {
                self.failures += 1;
                info!(failures = self.failures, "wrong password");
                let reason = Reason::wrong_password(self.failures);
                self.set_phase(Phase::NeedPassword, SessionState::Authenticating, Some(reason));
                None
            }
            AuthResult::Rejected { reason } => {
                info!(?reason, "rejected by host");
                Some(rejected(reason))
            }
        }
    }

    fn on_connected_msg(&mut self, msg: SessionMsg) -> Option<End> {
        match msg {
            SessionMsg::VideoFrame(frame) => return self.on_frame(frame),
            SessionMsg::DisplayList { displays, active } => {
                let (displays, active) = sanitize_displays(displays, active);
                self.emit(ServiceEvent::Displays { session_id: self.id.to_string(), displays, active })
            }
            SessionMsg::Chat { text } => self.emit(ServiceEvent::Chat {
                session_id: self.id.to_string(),
                from_me: false,
                text: cap_chat(text),
                ts_ms: now_ms(),
            }),
            SessionMsg::Clipboard(ClipboardData::Text(text)) => {
                if !self.clipboard_active() {
                    debug!("peer clipboard ignored (sync off or not granted)");
                } else if let Err(e) = self.inner.backends.clipboard.set(ClipboardData::Text(text.clone())) {
                    debug!(error = %e, len = text.len(), "peer clipboard not applied");
                } else {
                    self.emit(ServiceEvent::Clipboard { session_id: self.id.to_string(), text });
                }
            }
            SessionMsg::PermissionsChanged(from_host) => {
                let granted = self.set_granted(from_host);
                info!(?granted, "host changed permissions");
                // Revoking file transfer cancels every transfer (`not_allowed`).
                self.transfers.set_allowed(granted.file_transfer);
                self.inner.update(self.id, |s| s.granted = Some(granted));
                self.refresh_clipboard();
            }
            msg if is_file_msg(&msg) => self.transfers.on_msg(msg),
            other => debug!(msg = kind(&other), "ignoring message"),
        }
        None
    }

    fn on_frame(&mut self, frame: VideoFrame) -> Option<End> {
        // Always ack, so an honest host with a glitch keeps streaming.
        let ack = SessionMsg::FrameAck { seq: frame.seq };
        if let Err(why) = validate_frame(&frame) {
            self.bad_frames += 1;
            debug!(why, seq = frame.seq, bad = self.bad_frames, "dropping invalid frame");
            self.out.send(ack);
            if self.bad_frames >= MAX_BAD_FRAMES {
                warn!("the host keeps sending invalid video; ending the session");
                self.out.send(SessionMsg::Close { reason: CloseReason::ProtocolError });
                return Some(End::failed_detail(ReasonCode::ProtocolError, "The remote device sent invalid video."));
            }
            self.out.send(SessionMsg::RequestKeyframe);
            return None;
        }
        self.bad_frames = 0;
        self.meter.add(frame_bytes(&frame));
        if let Some(sink) = &self.sink {
            // The sink is app code: a panic in it must not take the session down.
            let keep = std::panic::catch_unwind(AssertUnwindSafe(|| sink(&frame))).unwrap_or_else(|_| {
                warn!("video sink panicked; detaching it");
                false
            });
            if !keep {
                debug!("video sink detached");
                self.sink = None;
            }
        }
        self.out.send(ack);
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
                self.out.send(SessionMsg::Close { reason: CloseReason::UserClosed });
                return Some(End::closed(ReasonCode::EndedByMe));
            }
            Some(Cmd::AttachVideo(sink)) => {
                self.sink = Some(sink);
                if self.connected() {
                    self.out.send(SessionMsg::RequestKeyframe);
                }
            }
            Some(Cmd::Input(events)) => {
                if self.connected() && self.granted().control_input {
                    for ev in events {
                        self.out.send(SessionMsg::Input(ev));
                    }
                }
            }
            Some(Cmd::Password(password)) => {
                if self.phase == Phase::NeedPassword {
                    self.send_auth(Some(password));
                }
            }
            Some(Cmd::SelectDisplay(index)) => {
                if self.connected() {
                    self.out.send(SessionMsg::SelectDisplay { index });
                }
            }
            Some(Cmd::Quality(q)) => {
                if self.connected() {
                    self.out.send(SessionMsg::SetQuality(q));
                }
            }
            Some(Cmd::Chat(text)) => {
                if self.connected() {
                    let text = cap_chat(text);
                    self.out.send(SessionMsg::Chat { text: text.clone() });
                    self.emit(ServiceEvent::Chat { session_id: self.id.to_string(), from_me: true, text, ts_ms: now_ms() });
                }
            }
            Some(Cmd::ClipboardText(text)) => {
                if self.connected() && self.granted().clipboard {
                    self.out.send(SessionMsg::Clipboard(ClipboardData::Text(text)));
                }
            }
            Some(Cmd::ClipboardSync(on)) => {
                self.clip_sync = on;
                self.refresh_clipboard();
            }
            Some(Cmd::SendFiles(jobs)) => self.transfers.queue(jobs),
            Some(Cmd::CancelTransfer(id)) => self.transfers.cancel(id),
            Some(Cmd::Permissions(_)) => {}
        }
        None
    }

    // ------------------------------------------------------------------ timers

    fn stats(&mut self) {
        if !self.connected() {
            return;
        }
        let (fps, kbps) = self.meter.take();
        self.emit(ServiceEvent::Stats { session_id: self.id.to_string(), fps, kbps, latency_ms: self.latency });
    }

    fn housekeeping(&mut self) -> Option<End> {
        let t = &self.inner.tuning;
        if self.last_rx.elapsed() > t.dead_after {
            info!("peer silent for too long");
            self.out.send(SessionMsg::Close { reason: CloseReason::Timeout });
            return Some(End::failed(ReasonCode::TimedOut));
        }
        let in_phase = self.phase_since.elapsed();
        match self.phase {
            Phase::Hello if in_phase > t.handshake_timeout => {
                self.out.send(SessionMsg::Close { reason: CloseReason::Timeout });
                Some(End::failed_detail(ReasonCode::HandshakeTimeout, "The remote device did not answer."))
            }
            Phase::AwaitAnswer if in_phase > t.answer_timeout => {
                self.out.send(SessionMsg::Close { reason: CloseReason::Timeout });
                Some(rejected(RejectReason::Timeout))
            }
            _ => None,
        }
    }
}

/// Variant name for logs (never the content).
pub(crate) fn kind(msg: &SessionMsg) -> &'static str {
    match msg {
        SessionMsg::Identity { .. } => "Identity",
        SessionMsg::ViewerHello(_) => "ViewerHello",
        SessionMsg::HostHello { .. } => "HostHello",
        SessionMsg::AuthRequest { .. } => "AuthRequest",
        SessionMsg::AuthResult(_) => "AuthResult",
        SessionMsg::DisplayList { .. } => "DisplayList",
        SessionMsg::VideoFrame(_) => "VideoFrame",
        SessionMsg::FrameAck { .. } => "FrameAck",
        SessionMsg::SelectDisplay { .. } => "SelectDisplay",
        SessionMsg::SetQuality(_) => "SetQuality",
        SessionMsg::RequestKeyframe => "RequestKeyframe",
        SessionMsg::Input(_) => "Input",
        SessionMsg::Clipboard(_) => "Clipboard",
        SessionMsg::Chat { .. } => "Chat",
        SessionMsg::FileOffer { .. } => "FileOffer",
        SessionMsg::FileAccept { .. } => "FileAccept",
        SessionMsg::FileChunk { .. } => "FileChunk",
        SessionMsg::FileDone { .. } => "FileDone",
        SessionMsg::FileCancel { .. } => "FileCancel",
        SessionMsg::Ping { .. } => "Ping",
        SessionMsg::Pong { .. } => "Pong",
        SessionMsg::PermissionsChanged(_) => "PermissionsChanged",
        SessionMsg::Close { .. } => "Close",
        SessionMsg::FileAck { .. } => "FileAck",
        #[allow(unreachable_patterns)] // variants appended to the protocol later
        _ => "Other",
    }
}
