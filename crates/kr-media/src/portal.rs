//! Linux on Wayland: one desktop-portal session for the screen, the mouse and
//! the keyboard.
//!
//! Wayland lets no program see the screen or press keys by itself. The desktop
//! (KDE Plasma, GNOME) does it for programs the user allows, through
//! `org.freedesktop.portal.RemoteDesktop`: it asks once, in its own window,
//! which screen to share, and hands back PipeWire video streams plus calls that
//! move the pointer and press keys. The answer is kept as a restore token
//! ([`init`]), so later sessions start without a question, also when
//! nobody is at the computer.
//!
//! * [`open`] returns the session in use, or asks for one. The capture thread
//!   holds it for as long as it streams; when the last holder lets go, the
//!   session closes and the desktop's "being shared" sign goes away.
//! * [`current`] never asks. Input uses it: nothing can be controlled unless
//!   the screen is being shared.
//!
//! X11 desktops don't use this (xcap and XTest work there), nor do Wayland
//! desktops without the RemoteDesktop portal ([`supported`]).

use std::os::fd::OwnedFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use ashpd::desktop::remote_desktop::{Axis, DeviceType, KeyState, RemoteDesktop, SelectDevicesOptions};
use ashpd::desktop::screencast::{CursorMode, Screencast, SelectSourcesOptions, SourceType};
use ashpd::desktop::{PersistMode, ResponseError, Session};
use futures_channel::oneshot;
use futures_util::future::{Either, FutureExt, Shared, select};
use futures_util::{StreamExt, pin_mut};
use pollster::block_on;
use tracing::{debug, info, warn};

use crate::MediaError;
use crate::display::{DesktopRect, DisplayLayout};

/// How long the desktop's question may stay open before the session gives up.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(120);
/// How soon to look for the portal again when it wasn't there.
const ASK_AGAIN: Duration = Duration::from_secs(10);
/// The file holding the restore token, in the folder given to [`init`].
const TOKEN_FILE: &str = "linux-screen-sharing";
/// Its second line when the user didn't allow control.
const SEE_ONLY: &str = "see-only";

/// Why a stream ends when the user stops sharing from the desktop's own sign.
pub(crate) const STOPPED: &str = "Sharing the screen was stopped.";

static STATE_DIR: OnceLock<PathBuf> = OnceLock::new();
static APP_ID: OnceLock<String> = OnceLock::new();
/// Taken while asking, so two sessions starting together share one question.
static OPENING: Mutex<()> = Mutex::new(());
static CURRENT: Mutex<Weak<PortalSession>> = Mutex::new(Weak::new());

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Call before anything else here; the first call wins. `state_dir`: where to
/// keep the desktop's permission between runs (without it the desktop asks each
/// time the screen is shared). `app_id`: the name of the app's menu entry, without
/// `.desktop`. The portal shows that app's name and keeps the permission for it,
/// however the app was started.
pub fn init(state_dir: PathBuf, app_id: Option<String>) {
    let _ = STATE_DIR.set(state_dir);
    if let Some(id) = app_id {
        let _ = APP_ID.set(id);
    }
}

/// Tell the portal which app this is. It must be the first call on the
/// connection. Portals before 1.20 don't have it, and find the name themselves
/// when the app is started from the menu.
fn register() {
    let Some(id) = APP_ID.get() else { return };
    let app_id = match ashpd::AppID::try_from(id.as_str()) {
        Ok(a) => a,
        Err(e) => return warn!(id, error = %e, "not an app ID"),
    };
    // The menu entry may have been written a moment ago.
    for wait_ms in [0, 200, 500, 1000] {
        std::thread::sleep(Duration::from_millis(wait_ms));
        match block_on(ashpd::register_host_app(app_id.clone())) {
            Ok(()) => return info!(id, "known to the desktop portal"),
            Err(e) if e.to_string().contains("App info not found") => {}
            Err(e) => return debug!(id, error = %e, "the desktop portal takes no app ID"),
        }
    }
    debug!(id, "no menu entry for the desktop portal to find");
}

/// Whether this login session runs on Wayland.
pub fn is_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
        || std::env::var("XDG_SESSION_TYPE").is_ok_and(|v| v.eq_ignore_ascii_case("wayland"))
}

/// Whether the desktop can share the screen *and* take input for us (Wayland
/// with the RemoteDesktop portal). Remembers a yes; looks again later after a no,
/// as the app may start at login before the desktop's portal does.
pub fn supported() -> bool {
    version() >= 1
}

/// Whether the desktop can remember the answer (version 2 of the portal).
pub(crate) fn remembers() -> bool {
    version() >= 2
}

/// The portal's version, 0 where there is none.
fn version() -> u32 {
    static FOUND: OnceLock<u32> = OnceLock::new();
    static MISSING_AT: Mutex<Option<Instant>> = Mutex::new(None);
    if !is_wayland() {
        return 0;
    }
    if let Some(v) = FOUND.get() {
        return *v;
    }
    let mut missing_at = lock(&MISSING_AT);
    if missing_at.is_some_and(|t| t.elapsed() < ASK_AGAIN) {
        return 0;
    }
    if missing_at.is_none() {
        register();
    }
    match block_on(RemoteDesktop::new()) {
        Ok(p) => {
            info!(version = p.version(), "RemoteDesktop portal found");
            *FOUND.get_or_init(|| p.version())
        }
        Err(e) => {
            if missing_at.is_none() {
                warn!(error = %e, "no RemoteDesktop portal: this Wayland desktop can't be controlled");
            }
            *missing_at = Some(Instant::now());
            0
        }
    }
}

/// What the user allowed before, so that sharing starts without a question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remembered {
    token: String,
    /// The mouse and keyboard too, not only seeing the screen. GNOME has a
    /// switch for it in its question, off at first.
    pub control: bool,
}

/// What the user allowed before; `None`: the desktop will ask.
pub fn remembered() -> Option<Remembered> {
    let text = std::fs::read_to_string(token_path()?).ok()?;
    let mut lines = text.lines();
    let token = lines.next().unwrap_or_default().trim();
    let control = lines.next().map(str::trim) != Some(SEE_ONLY);
    (!token.is_empty() && token.len() <= 256).then(|| Remembered { token: token.to_string(), control })
}

fn token_path() -> Option<PathBuf> {
    STATE_DIR.get().map(|d| d.join(TOKEN_FILE))
}

/// A token works once; each start hands out the next one. `None` (the user chose
/// not to be remembered, or took the permission back) forgets the old one.
fn save_token(token: Option<&str>, control: bool) {
    let Some(path) = token_path() else { return };
    let result = match token {
        Some(t) => write_private(&path, &format!("{t}\n{}\n", if control { "control" } else { SEE_ONLY })),
        None => match std::fs::remove_file(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            r => r,
        },
    };
    if let Err(e) = result {
        warn!(error = %e, "cannot keep the screen sharing permission; the desktop will ask again");
    }
}

fn write_private(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let mut f = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()?;
    std::fs::rename(&tmp, path)
}

/// Resolves when its [`CancelGuard`] is dropped: takes the desktop's question
/// off the screen when the session that needed it has gone.
#[derive(Clone)]
pub(crate) struct Cancel(Shared<oneshot::Receiver<()>>);

pub(crate) struct CancelGuard(#[allow(dead_code, reason = "dropping it is the signal")] oneshot::Sender<()>);

pub(crate) fn cancel_pair() -> (CancelGuard, Cancel) {
    let (tx, rx) = oneshot::channel();
    (CancelGuard(tx), Cancel(rx.shared()))
}

/// One shared screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PortalStream {
    pub node: u32,
    /// Place and size in the desktop's own units (before scaling to pixels):
    /// what pointer positions are given in.
    pub rect: DesktopRect,
}

/// A running portal session. Closes when dropped.
pub struct PortalSession {
    remote: RemoteDesktop,
    session: Arc<Session<RemoteDesktop>>,
    streams: Vec<PortalStream>,
    pipewire: OwnedFd,
    pointer: bool,
    keyboard: bool,
    /// The user stopped sharing from the desktop's own sign, or logged out.
    closed: Arc<AtomicBool>,
    /// What we hold down, let go before closing.
    held: Mutex<Vec<Held>>,
    /// Ends the thread that waits for the desktop to close the session.
    _watch: oneshot::Sender<()>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    Key(i32),
    Button(i32),
}

/// The session in use, if the screen is being shared now. Never asks.
pub fn current() -> Option<Arc<PortalSession>> {
    lock(&CURRENT).upgrade().filter(|s| !s.is_closed())
}

/// The session in use, or a new one: asks the user unless they allowed it
/// before. Blocks until they answer, `cancel` resolves or two minutes pass.
pub(crate) fn open(cancel: &Cancel) -> Result<Arc<PortalSession>, MediaError> {
    open_with(cancel, true)
}

fn open_with(cancel: &Cancel, use_remembered: bool) -> Result<Arc<PortalSession>, MediaError> {
    let _one_at_a_time = lock(&OPENING);
    if let Some(s) = current() {
        return Ok(s);
    }
    let session = Arc::new(block_on(async {
        let ask = PortalSession::start(if use_remembered { remembered() } else { None });
        let timeout = async_io::Timer::after(ANSWER_TIMEOUT);
        let cancelled = cancel.0.clone();
        pin_mut!(ask, cancelled);
        match select(ask, select(cancelled, timeout)).await {
            Either::Left((result, _)) => result,
            Either::Right((Either::Left(_), _)) => Err(MediaError::StreamClosed),
            Either::Right((Either::Right(_), _)) => {
                Err(MediaError::Refused("Nobody answered the question about sharing the screen."))
            }
        }
    })?);
    *lock(&CURRENT) = Arc::downgrade(&session);
    Ok(session)
}

/// Ask now, so later sessions start without a question. Always asks, so that the
/// user can choose again; if they cancel, what they allowed before stays. Does
/// nothing while the screen is being shared. Returns whether the desktop will
/// remember the answer.
pub fn request() -> bool {
    let (_guard, cancel) = cancel_pair();
    match open_with(&cancel, false) {
        Ok(_) => remembered().is_some(),
        Err(e) => {
            info!(error = %e, "screen sharing was not allowed");
            false
        }
    }
}

fn perr(e: ashpd::Error) -> MediaError {
    match e {
        ashpd::Error::Response(ResponseError::Cancelled) => {
            MediaError::Refused("Sharing the screen was not allowed.")
        }
        e => MediaError::Capture(format!("desktop portal: {e}")),
    }
}

/// Closes the session unless it is handed on: a question nobody waits for any
/// more (cancelled, timed out) leaves the screen with it.
struct CloseOnDrop(Option<Arc<Session<RemoteDesktop>>>);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        if let Some(s) = self.0.take()
            && let Err(e) = close(s)
        {
            warn!(error = %e, "cannot start closing the portal session");
        }
    }
}

/// Close on a thread of its own: this can be dropped inside [`block_on`].
fn close(session: Arc<Session<RemoteDesktop>>) -> std::io::Result<()> {
    std::thread::Builder::new()
        .name("kr-portal-close".into())
        .spawn(move || {
            if let Err(e) = block_on(session.close()) {
                debug!(error = %e, "portal session was already closed");
            }
        })
        .map(drop)
}

impl PortalSession {
    async fn start(before: Option<Remembered>) -> Result<Self, MediaError> {
        let remote = RemoteDesktop::new().await.map_err(perr)?;
        let cast = Screencast::new().await.map_err(perr)?;
        let session = Arc::new(remote.create_session(Default::default()).await.map_err(perr)?);
        let mut guard = CloseOnDrop(Some(session.clone()));

        // Remembering needs version 2 of the portal; version 1 ignores both options.
        let devices = SelectDevicesOptions::default()
            .set_devices(DeviceType::KEYBOARD | DeviceType::POINTER)
            .set_persist_mode(PersistMode::ExplicitlyRevoked)
            .set_restore_token(before.as_ref().map(|r| r.token.as_str()));
        remote.select_devices(&session, devices).await.and_then(|r| r.response()).map_err(perr)?;
        let sources = SelectSourcesOptions::default()
            .set_sources(SourceType::MONITOR)
            .set_multiple(true)
            .set_cursor_mode(CursorMode::EMBEDDED);
        cast.select_sources(&session, sources).await.and_then(|r| r.response()).map_err(perr)?;

        info!(remembered = before.is_some(), "asking the desktop to share the screen");
        let chosen = remote.start(&session, None, Default::default()).await.and_then(|r| r.response()).map_err(perr)?;
        let (pointer, keyboard) =
            (chosen.devices().contains(DeviceType::POINTER), chosen.devices().contains(DeviceType::KEYBOARD));
        save_token(chosen.restore_token(), pointer && keyboard);

        let mut streams: Vec<PortalStream> = chosen
            .streams()
            .iter()
            .map(|s| {
                let (x, y) = s.position().unwrap_or((0, 0));
                let (w, h) = s.size().unwrap_or((0, 0));
                let rect = DesktopRect { x, y, width: w.max(0) as u32, height: h.max(0) as u32 };
                PortalStream { node: s.pipe_wire_node_id(), rect }
            })
            .collect();
        streams.sort_by_key(|s| (s.rect.x, s.rect.y, s.node));
        if streams.is_empty() {
            return Err(MediaError::Refused("No screen was chosen to share."));
        }
        let pipewire = cast.open_pipe_wire_remote(&session, Default::default()).await.map_err(perr)?;

        let closed = Arc::new(AtomicBool::new(false));
        let (watch, stop) = oneshot::channel();
        watch_closed(session.clone(), closed.clone(), stop);
        info!(screens = streams.len(), pointer, keyboard, "the desktop shares the screen");
        guard.0 = None;
        Ok(Self {
            remote,
            session,
            streams,
            pipewire,
            pointer,
            keyboard,
            closed,
            held: Mutex::new(Vec::new()),
            _watch: watch,
        })
    }

    /// The desktop ended the session: the user stopped sharing, or logged out.
    pub(crate) fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    pub(crate) fn pipewire_fd(&self) -> std::io::Result<OwnedFd> {
        self.pipewire.try_clone()
    }

    pub(crate) fn stream(&self, display: u32) -> Option<PortalStream> {
        self.streams.get(display as usize).copied()
    }

    /// The shared screens, in protocol order.
    pub(crate) fn layouts(&self) -> Vec<DisplayLayout> {
        self.streams
            .iter()
            .enumerate()
            .map(|(i, s)| DisplayLayout {
                index: i as u32,
                id: s.node,
                bounds: s.rect,
                pixel_width: s.rect.width,
                pixel_height: s.rect.height,
                scale: 1.0,
                primary: i == 0,
            })
            .collect()
    }

    /// Whether the user also allowed the mouse and the keyboard.
    pub fn allows_input(&self) -> (bool, bool) {
        (self.pointer, self.keyboard)
    }

    fn call(&self, sent: Result<(), ashpd::Error>) -> Result<(), MediaError> {
        sent.map_err(|e| MediaError::Capture(format!("desktop portal: {e}")))
    }

    fn note(&self, held: Held, down: bool) {
        let mut all = lock(&self.held);
        all.retain(|h| *h != held);
        if down {
            all.push(held);
        }
    }

    /// Move the pointer to a desktop position (the space of [`crate::display_layout`]).
    pub fn pointer_to(&self, x: i32, y: i32) -> Result<(), MediaError> {
        let Some((node, px, py)) = locate(&self.streams, x, y) else { return Ok(()) };
        self.call(block_on(self.remote.notify_pointer_motion_absolute(&self.session, node, px, py, Default::default())))
    }

    /// Press or release a mouse button (`linux/input-event-codes.h`, `BTN_*`).
    pub fn button(&self, code: i32, down: bool) -> Result<(), MediaError> {
        self.note(Held::Button(code), down);
        self.call(block_on(self.remote.notify_pointer_button(&self.session, code, state(down), Default::default())))
    }

    /// Turn the wheel by whole clicks, positive = right/down.
    pub fn wheel(&self, dx: i32, dy: i32) -> Result<(), MediaError> {
        for (axis, steps) in [(Axis::Vertical, dy), (Axis::Horizontal, dx)] {
            if steps != 0 {
                let sent = self.remote.notify_pointer_axis_discrete(&self.session, axis, steps, Default::default());
                self.call(block_on(sent))?;
            }
        }
        Ok(())
    }

    /// Press or release a key by its place on the keyboard (`KEY_*` codes).
    pub fn key(&self, code: i32, down: bool) -> Result<(), MediaError> {
        self.note(Held::Key(code), down);
        self.call(block_on(self.remote.notify_keyboard_keycode(&self.session, code, state(down), Default::default())))
    }

    /// Type one character by its X keysym.
    pub fn keysym(&self, sym: i32) -> Result<(), MediaError> {
        for down in [true, false] {
            let sent = self.remote.notify_keyboard_keysym(&self.session, sym, state(down), Default::default());
            self.call(block_on(sent))?;
        }
        Ok(())
    }
}

impl Drop for PortalSession {
    fn drop(&mut self) {
        if !self.is_closed() {
            // A key still down would stay down for the person at the computer.
            let held = std::mem::take(&mut *lock(&self.held));
            for h in held.into_iter().rev() {
                let _ = match h {
                    Held::Key(c) => self.key(c, false),
                    Held::Button(c) => self.button(c, false),
                };
            }
            if let Err(e) = block_on(self.session.close()) {
                debug!(error = %e, "portal session was already closed");
            }
        }
        info!("the desktop no longer shares the screen");
    }
}

fn state(down: bool) -> KeyState {
    if down { KeyState::Pressed } else { KeyState::Released }
}

/// The stream under a desktop position, and the position inside it.
fn locate(streams: &[PortalStream], x: i32, y: i32) -> Option<(u32, f64, f64)> {
    let inside = |r: &DesktopRect| {
        let (dx, dy) = (x as i64 - r.x as i64, y as i64 - r.y as i64);
        dx >= 0 && dy >= 0 && dx < r.width as i64 && dy < r.height as i64
    };
    let s = streams.iter().find(|s| inside(&s.rect))?;
    Some((s.node, (x - s.rect.x) as f64, (y - s.rect.y) as f64))
}

/// Notice when the desktop closes the session (its "stop sharing" button).
fn watch_closed(session: Arc<Session<RemoteDesktop>>, closed: Arc<AtomicBool>, stop: oneshot::Receiver<()>) {
    let spawned = std::thread::Builder::new().name("kr-portal-watch".into()).spawn(move || {
        block_on(async {
            let signals = match session.receive_closed().await {
                Ok(s) => s,
                Err(e) => return debug!(error = %e, "cannot watch the portal session"),
            };
            pin_mut!(signals);
            if let Either::Left(_) = select(signals.next(), stop).await {
                info!("screen sharing was stopped from the desktop");
                closed.store(true, Ordering::Relaxed);
            }
        });
    });
    if let Err(e) = spawned {
        warn!(error = %e, "cannot watch the portal session");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(node: u32, x: i32, y: i32, width: u32, height: u32) -> PortalStream {
        PortalStream { node, rect: DesktopRect { x, y, width, height } }
    }

    #[test]
    fn positions_are_relative_to_the_screen_they_are_on() {
        let s = [stream(40, 0, 0, 1536, 864), stream(41, 1536, 100, 1920, 1080)];
        assert_eq!(locate(&s, 0, 0), Some((40, 0.0, 0.0)));
        assert_eq!(locate(&s, 1535, 863), Some((40, 1535.0, 863.0)));
        assert_eq!(locate(&s, 1536, 100), Some((41, 0.0, 0.0)));
        assert_eq!(locate(&s, 2000, 600), Some((41, 464.0, 500.0)));
        // Above the second screen: on none of them.
        assert_eq!(locate(&s, 2000, 50), None);
        assert_eq!(locate(&[], 0, 0), None);
    }

    #[test]
    fn the_token_is_kept_privately_and_forgotten() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("kr-portal-test-{}", std::process::id()));
        init(dir.clone(), None);
        assert_eq!(remembered(), None);
        save_token(Some("abc-123"), true);
        assert_eq!(remembered(), Some(Remembered { token: "abc-123".into(), control: true }));
        save_token(Some("abc-124"), false);
        assert_eq!(remembered(), Some(Remembered { token: "abc-124".into(), control: false }));
        let mode = std::fs::metadata(dir.join(TOKEN_FILE)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        save_token(None, true);
        save_token(None, true);
        assert_eq!(remembered(), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn dropping_the_guard_cancels() {
        let (guard, cancel) = cancel_pair();
        assert!(cancel.0.clone().now_or_never().is_none());
        drop(guard);
        assert!(cancel.0.clone().now_or_never().is_some());
    }
}
