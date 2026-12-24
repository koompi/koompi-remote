//! Input injection on a dedicated OS thread.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use kr_media::{DesktopRect, DisplayLayout, MediaError};
use kr_proto::session::{InputEvent, MouseButton};
use tracing::{debug, info, warn};

use crate::InputError;
use crate::coords::{map_point, virtual_desktop};

/// Max characters injected per `Text` event.
const MAX_TEXT_CHARS: usize = 4096;
/// Max length of a `KeyboardEvent.code` string we look up.
const MAX_CODE_LEN: usize = 32;
/// Display geometry is re-read at most this often (and on unknown indices).
const LAYOUT_TTL: Duration = Duration::from_secs(2);
const LAYOUT_MIN_REFRESH: Duration = Duration::from_millis(250);
/// After the backend fails to open (e.g. no Accessibility permission), retry this often.
const BACKEND_RETRY: Duration = Duration::from_secs(2);
/// Most events waiting in the injector queue (moves and wheel are coalesced,
/// so they rarely count more than once).
pub const MAX_QUEUED_EVENTS: usize = 512;
/// Most text bytes waiting in the injector queue (each `Text` event is first
/// truncated to 4096 characters).
pub const MAX_QUEUED_TEXT_BYTES: usize = 256 * 1024;
/// Text is injected in pieces this long, re-checking for cancellation between them.
const TEXT_CHUNK_CHARS: usize = 64;
/// Overflow drops by [`Injector::inject`] are logged at most this often.
const DROP_LOG_EVERY_MS: u64 = 1000;
const MAX_WHEEL_SUM: f32 = 1.0e6;

/// What a platform backend must do. Coordinates are desktop coordinates.
pub(crate) trait Backend {
    fn move_to(&mut self, x: i32, y: i32, virtual_desktop: DesktopRect) -> Result<(), InputError>;
    fn button(&mut self, button: MouseButton, down: bool) -> Result<(), InputError>;
    /// Pixel deltas, positive = right/down (browser `WheelEvent` semantics).
    fn scroll(&mut self, dx: f32, dy: f32) -> Result<(), InputError>;
    /// Returns `Ok(false)` if `code` has no mapping on this platform.
    fn key(&mut self, code: &str, down: bool) -> Result<bool, InputError>;
    fn text(&mut self, text: &str) -> Result<(), InputError>;
}

pub(crate) type BackendFactory<B> = Box<dyn FnMut() -> Result<B, InputError> + Send>;
pub(crate) type LayoutSource = Box<dyn FnMut() -> Result<Vec<DisplayLayout>, MediaError> + Send>;

/// Platform-independent injection state machine (held keys/buttons, display
/// mapping, lazy backend). Unit-tested with a recording backend.
pub(crate) struct Core<B: Backend> {
    factory: BackendFactory<B>,
    backend: Option<B>,
    retry_at: Instant,
    layout_source: LayoutSource,
    layouts: Vec<DisplayLayout>,
    layouts_at: Option<Instant>,
    held_keys: Vec<String>,
    held_buttons: Vec<MouseButton>,
}

impl<B: Backend> Core<B> {
    pub(crate) fn new(factory: BackendFactory<B>, layout_source: LayoutSource) -> Self {
        Self {
            factory,
            backend: None,
            retry_at: Instant::now(),
            layout_source,
            layouts: Vec::new(),
            layouts_at: None,
            held_keys: Vec::new(),
            held_buttons: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn backend_mut(&mut self) -> Option<&mut B> {
        self.backend.as_mut()
    }

    fn backend(&mut self) -> Option<&mut B> {
        if self.backend.is_none() && Instant::now() >= self.retry_at {
            match (self.factory)() {
                Ok(b) => {
                    info!("input backend ready");
                    self.backend = Some(b);
                }
                Err(e) => {
                    warn!(error = %e, "input backend unavailable; dropping input events");
                    self.retry_at = Instant::now() + BACKEND_RETRY;
                }
            }
        }
        self.backend.as_mut()
    }

    /// Do the slow, side-effect-free setup (open the backend, refresh stale
    /// display geometry) so the caller's last cancellation check happens
    /// immediately before injection.
    pub(crate) fn prepare(&mut self) {
        let _ = self.backend();
        self.refresh_layouts(false);
    }

    /// Inject already-sanitised text.
    pub(crate) fn text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if let Some(b) = self.backend()
            && let Err(e) = b.text(text)
        {
            warn!(error = %e, "text injection failed");
        }
    }

    fn refresh_layouts(&mut self, force: bool) {
        let now = Instant::now();
        let stale = self.layouts_at.is_none_or(|t| now.duration_since(t) > LAYOUT_TTL);
        let may_force = self.layouts_at.is_none_or(|t| now.duration_since(t) > LAYOUT_MIN_REFRESH);
        if stale || (force && may_force) {
            match (self.layout_source)() {
                Ok(l) => self.layouts = l,
                Err(e) => warn!(error = %e, "cannot read display layout"),
            }
            self.layouts_at = Some(now);
        }
    }

    /// Desktop point for normalised coordinates on `display`.
    fn point(&mut self, display: u32, x: f32, y: f32) -> Option<((i32, i32), DesktopRect)> {
        self.refresh_layouts(false);
        if !self.layouts.iter().any(|l| l.index == display) {
            self.refresh_layouts(true);
        }
        let l = self.layouts.iter().find(|l| l.index == display)?;
        let p = map_point(x, y, &l.bounds)?;
        let vd = virtual_desktop(&self.layouts)?;
        Some((p, vd))
    }

    fn move_to(&mut self, display: u32, x: f32, y: f32) -> Result<(), InputError> {
        let Some(((px, py), vd)) = self.point(display, x, y) else {
            let index = display;
            debug!(index, "pointer event for unknown display or bad coordinates ignored");
            return Ok(());
        };
        match self.backend() {
            Some(b) => b.move_to(px, py, vd),
            None => Ok(()),
        }
    }

    pub(crate) fn handle(&mut self, display: u32, ev: InputEvent) {
        let res = match ev {
            InputEvent::MouseMove { x, y } => self.move_to(display, x, y),
            InputEvent::MouseButton { button, down, x, y } => self.move_to(display, x, y).and_then(|()| {
                let Some(b) = self.backend() else { return Ok(()) };
                b.button(button, down)?;
                if down {
                    if !self.held_buttons.contains(&button) {
                        self.held_buttons.push(button);
                    }
                } else {
                    self.held_buttons.retain(|h| *h != button);
                }
                Ok(())
            }),
            InputEvent::Wheel { dx, dy } => match self.backend() {
                Some(b) => b.scroll(dx, dy),
                None => Ok(()),
            },
            InputEvent::Key { code, down } => self.key(&code, down),
            InputEvent::Text { text } => {
                self.text(&sanitize_text(&text));
                Ok(())
            }
            InputEvent::ReleaseAll => {
                self.release_all();
                Ok(())
            }
        };
        if let Err(e) = res {
            warn!(error = %e, "input injection failed");
        }
    }

    fn key(&mut self, code: &str, down: bool) -> Result<(), InputError> {
        if code.is_empty() || code.len() > MAX_CODE_LEN || !code.bytes().all(|b| b.is_ascii_alphanumeric()) {
            debug!("ignoring malformed key code");
            return Ok(());
        }
        let Some(b) = self.backend() else { return Ok(()) };
        if !b.key(code, down)? {
            debug!(code, "no native mapping for key");
            return Ok(());
        }
        if down {
            if !self.held_keys.iter().any(|k| k == code) {
                self.held_keys.push(code.to_string());
            }
        } else {
            self.held_keys.retain(|k| k != code);
        }
        Ok(())
    }

    /// Release every key and button we pressed and have not released yet
    /// (keys in reverse press order, so modifiers go last).
    pub(crate) fn release_all(&mut self) {
        let keys = std::mem::take(&mut self.held_keys);
        let buttons = std::mem::take(&mut self.held_buttons);
        if keys.is_empty() && buttons.is_empty() {
            return;
        }
        let Some(b) = self.backend.as_mut() else { return };
        for k in keys.iter().rev() {
            if let Err(e) = b.key(k, false) {
                warn!(error = %e, "failed to release key");
            }
        }
        for btn in buttons {
            if let Err(e) = b.button(btn, false) {
                warn!(error = %e, "failed to release mouse button");
            }
        }
        debug!(keys = keys.len(), "released held input");
    }

    #[cfg(test)]
    pub(crate) fn held(&self) -> (Vec<String>, Vec<MouseButton>) {
        (self.held_keys.clone(), self.held_buttons.clone())
    }
}

/// Drop control characters (except newline and tab) and cap the length.
pub(crate) fn sanitize_text(text: &str) -> String {
    text.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).take(MAX_TEXT_CHARS).collect()
}

/// Keep at most `max` characters, releasing any excess allocation (queued
/// memory is accounted by capacity).
fn truncate_chars(mut s: String, max: usize) -> String {
    if let Some((i, _)) = s.char_indices().nth(max) {
        s.truncate(i);
    }
    s.shrink_to_fit();
    s
}

/// Split `s` into pieces of at most `n` characters.
fn char_chunks(s: &str, n: usize) -> impl Iterator<Item = &str> {
    let mut rest = s;
    std::iter::from_fn(move || {
        if rest.is_empty() {
            return None;
        }
        let end = rest.char_indices().nth(n).map_or(rest.len(), |(i, _)| i);
        let (head, tail) = rest.split_at(end);
        rest = tail;
        Some(head)
    })
}

fn add_wheel(a: f32, b: f32) -> f32 {
    let b = if b.is_finite() { b } else { 0.0 };
    (a + b).clamp(-MAX_WHEEL_SUM, MAX_WHEEL_SUM)
}

struct Queued {
    /// `Shared::epoch` when queued; stale after [`Injector::cancel_pending`].
    epoch: u64,
    display: u32,
    ev: InputEvent,
    /// Bytes counted against [`MAX_QUEUED_TEXT_BYTES`].
    cost: usize,
}

#[derive(Default)]
struct Queue {
    items: VecDeque<Queued>,
    text_bytes: usize,
}

/// State shared by the [`Injector`] handle and its thread. Control flags are
/// only set while holding `queue`, so the worker can never miss a wake-up.
struct Shared {
    queue: Mutex<Queue>,
    cv: Condvar,
    /// Bumped by `cancel_pending`/drop; events from older epochs are discarded.
    epoch: AtomicU64,
    /// Priority request: release held keys/buttons before anything else.
    release: AtomicBool,
    stop: AtomicBool,
    alive: AtomicBool,
    dropped: AtomicU64,
    last_drop_log_ms: AtomicU64,
    origin: Instant,
}

impl Shared {
    fn new() -> Self {
        Self {
            queue: Mutex::new(Queue::default()),
            cv: Condvar::new(),
            epoch: AtomicU64::new(0),
            release: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            alive: AtomicBool::new(true),
            dropped: AtomicU64::new(0),
            last_drop_log_ms: AtomicU64::new(0),
            origin: Instant::now(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn push(&self, display: u32, ev: InputEvent) -> Result<(), InputError> {
        // Bound per-event memory before it is queued.
        let ev = match ev {
            InputEvent::Text { text } => InputEvent::Text { text: truncate_chars(text, MAX_TEXT_CHARS) },
            InputEvent::Key { code, .. } if code.len() > MAX_CODE_LEN => {
                debug!("ignoring malformed key code");
                return Ok(());
            }
            ev => ev,
        };
        let cost = match &ev {
            InputEvent::Text { text } => text.capacity(),
            _ => 0,
        };
        let mut q = self.lock();
        if !self.alive.load(SeqCst) {
            return Err(InputError::Unavailable("input thread stopped".into()));
        }
        // Coalesce with the newest queued event: only the latest pointer
        // position matters, and wheel deltas add up.
        if let Some(last) = q.items.back_mut() {
            match (&mut last.ev, &ev) {
                (InputEvent::MouseMove { x, y }, InputEvent::MouseMove { x: nx, y: ny }) => {
                    (last.display, *x, *y) = (display, *nx, *ny);
                    return Ok(());
                }
                (InputEvent::Wheel { dx, dy }, InputEvent::Wheel { dx: ndx, dy: ndy }) => {
                    (*dx, *dy) = (add_wheel(*dx, *ndx), add_wheel(*dy, *ndy));
                    return Ok(());
                }
                _ => {}
            }
        }
        if q.items.len() >= MAX_QUEUED_EVENTS || q.text_bytes + cost > MAX_QUEUED_TEXT_BYTES {
            return Err(InputError::QueueFull);
        }
        q.text_bytes += cost;
        let epoch = self.epoch.load(SeqCst);
        q.items.push_back(Queued { epoch, display, ev, cost });
        drop(q);
        self.cv.notify_one();
        Ok(())
    }

    /// Priority path: takes effect before any queued event.
    fn control(&self, cancel: bool, stop: bool) {
        let mut q = self.lock();
        if cancel {
            self.epoch.fetch_add(1, SeqCst);
            let discarded = q.items.len();
            q.items.clear();
            q.text_bytes = 0;
            if discarded > 0 {
                debug!(discarded, "pending input discarded");
            }
        }
        if stop {
            self.stop.store(true, SeqCst);
        }
        self.release.store(true, SeqCst);
        drop(q);
        self.cv.notify_one();
    }

    /// Next event to inject; `None` when a release or stop must be handled first.
    fn next(&self) -> Option<Queued> {
        let mut q = self.lock();
        loop {
            if self.release.load(SeqCst) || self.stop.load(SeqCst) {
                return None;
            }
            if let Some(item) = q.items.pop_front() {
                q.text_bytes -= item.cost;
                return Some(item);
            }
            q = self.cv.wait(q).unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn cancelled(&self, epoch: u64) -> bool {
        self.stop.load(SeqCst) || self.epoch.load(SeqCst) != epoch
    }

    fn note_dropped(&self, e: &InputError) {
        self.dropped.fetch_add(1, SeqCst);
        // +interval so the very first drop is logged.
        let now = self.origin.elapsed().as_millis() as u64 + DROP_LOG_EVERY_MS;
        let last = self.last_drop_log_ms.load(SeqCst);
        if now.saturating_sub(last) >= DROP_LOG_EVERY_MS
            && self.last_drop_log_ms.compare_exchange(last, now, SeqCst, SeqCst).is_ok()
        {
            let dropped = self.dropped.swap(0, SeqCst);
            debug!(dropped, error = %e, "input events dropped");
        }
    }
}

/// Injects [`InputEvent`]s into the local OS from a dedicated thread.
///
/// * **Bounded queue** — at most [`MAX_QUEUED_EVENTS`] events and
///   [`MAX_QUEUED_TEXT_BYTES`] of text wait for injection. Consecutive mouse
///   moves are coalesced (latest position wins) and consecutive wheel events
///   are summed, so pointer floods never fill it.
/// * **Kill switch** — [`Injector::cancel_pending`] discards everything queued
///   so far and releases held input *before* anything else; only the backend
///   call already in progress (one key/button/move/wheel event, or one
///   64-character piece of text) can still complete.
/// * **No stuck keys** — every key and button pressed through the injector is
///   tracked; [`Injector::release_all`] and dropping the injector release them
///   on the same priority path.
///
/// The handle is `Send + Sync` and can be shared by several sessions.
pub struct Injector {
    shared: Arc<Shared>,
}

impl Injector {
    /// Start the injection thread. The OS backend is opened lazily on the
    /// first event (and retried every 2 s if, e.g., macOS Accessibility
    /// permission is missing), so this only fails if the thread cannot start.
    pub fn spawn() -> Result<Self, InputError> {
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        return Self::spawn_with(Box::new(crate::linux::open), Box::new(crate::linux::layouts));
        #[cfg(not(all(target_os = "linux", not(target_env = "ohos"))))]
        Self::spawn_with(Box::new(platform::open), Box::new(kr_media::display_layout))
    }

    pub(crate) fn spawn_with<B: Backend + 'static>(
        factory: BackendFactory<B>,
        layout_source: LayoutSource,
    ) -> Result<Self, InputError> {
        let shared = Arc::new(Shared::new());
        let worker = shared.clone();
        std::thread::Builder::new().name("kr-input".into()).spawn(move || {
            let core = Core::new(factory, layout_source);
            run(core, &worker);
        })?;
        Ok(Self { shared })
    }

    /// Queue `ev` for injection on `display` (an index into
    /// [`kr_media::list_displays`] ordering). Never blocks; if the queue is
    /// full the event is dropped (logged at debug level, rate-limited). Use
    /// [`Self::try_inject`] to detect a flooding peer.
    pub fn inject(&self, display: u32, ev: InputEvent) {
        if let Err(e) = self.shared.push(display, ev) {
            self.shared.note_dropped(&e);
        }
    }

    /// Like [`Self::inject`] but reports overflow: [`InputError::QueueFull`]
    /// when the bounded queue is full (the event is not queued), or
    /// [`InputError::Unavailable`] if the injection thread has died.
    pub fn try_inject(&self, display: u32, ev: InputEvent) -> Result<(), InputError> {
        self.shared.push(display, ev)
    }

    /// Kill switch: discard every event queued before this call without
    /// injecting it, then release all held keys and buttons. Takes effect
    /// immediately (not behind the backlog). Events queued afterwards are
    /// injected normally.
    pub fn cancel_pending(&self) {
        self.shared.control(true, false);
    }

    /// Release every key and mouse button currently held by the injector,
    /// ahead of any queued events (which are kept).
    pub fn release_all(&self) {
        self.shared.control(false, false);
    }

    /// Number of events waiting to be injected.
    pub fn queued_len(&self) -> usize {
        self.shared.lock().items.len()
    }
}

impl Drop for Injector {
    /// Discards the backlog, releases held input and stops the thread
    /// without waiting for it.
    fn drop(&mut self) {
        self.shared.control(true, true);
    }
}

fn run<B: Backend>(mut core: Core<B>, shared: &Shared) {
    struct Exit<'a>(&'a Shared);
    impl Drop for Exit<'_> {
        fn drop(&mut self) {
            self.0.alive.store(false, SeqCst);
        }
    }
    let _exit = Exit(shared);
    loop {
        if shared.release.swap(false, SeqCst) {
            core.release_all();
        }
        if shared.stop.load(SeqCst) {
            break;
        }
        let Some(item) = shared.next() else { continue };
        core.prepare();
        if shared.cancelled(item.epoch) {
            continue;
        }
        match item.ev {
            InputEvent::Text { text } => {
                for chunk in char_chunks(&sanitize_text(&text), TEXT_CHUNK_CHARS) {
                    if shared.release.swap(false, SeqCst) {
                        core.release_all();
                    }
                    if shared.cancelled(item.epoch) {
                        debug!("rest of cancelled text discarded");
                        break;
                    }
                    core.text(chunk);
                }
            }
            ev => core.handle(item.display, ev),
        }
    }
    core.release_all();
    debug!("input thread exiting");
}

// ---------------------------------------------------------------------------
// Platform backends
// ---------------------------------------------------------------------------

#[cfg(not(windows))]
pub(crate) mod platform {
    //! macOS (CGEvent) and Linux/X11 (XTest) through enigo. On Linux
    //! `crate::linux` chooses between this and the desktop portal.

    use enigo::{Axis, Button, Coordinate, Direction, Enigo, Keyboard, Mouse, NewConError, Settings};
    use kr_media::DesktopRect;
    use kr_proto::session::MouseButton;

    use super::Backend;
    use crate::InputError;
    use crate::coords::WheelAccumulator;

    fn ierr(e: enigo::InputError) -> InputError {
        InputError::Inject(e.to_string())
    }

    fn dir(down: bool) -> Direction {
        if down { Direction::Press } else { Direction::Release }
    }

    pub(crate) struct EnigoBackend {
        enigo: Enigo,
        wheel: WheelAccumulator,
    }

    pub(crate) fn open() -> Result<EnigoBackend, InputError> {
        #[cfg(target_os = "macos")]
        if kr_media::os_permissions().accessibility != kr_media::PermissionState::Granted {
            return Err(InputError::PermissionDenied);
        }
        let settings = Settings {
            // The UI asks for permission explicitly (kr_media::request_accessibility).
            open_prompt_to_get_permissions: false,
            release_keys_when_dropped: true,
            linux_delay: 0,
            ..Settings::default()
        };
        let enigo = Enigo::new(&settings).map_err(|e| match e {
            NewConError::NoPermission => InputError::PermissionDenied,
            other => InputError::Unavailable(other.to_string()),
        })?;
        // macOS: CGEvent scroll in pixels (1 px per unit). X11: one wheel
        // click (buttons 4–7) per 100 px, the Windows notch size browsers use.
        let px_per_unit = if cfg!(target_os = "macos") { 1.0 } else { 100.0 };
        Ok(EnigoBackend { enigo, wheel: WheelAccumulator::new(px_per_unit) })
    }

    impl Backend for EnigoBackend {
        fn move_to(&mut self, x: i32, y: i32, _vd: DesktopRect) -> Result<(), InputError> {
            self.enigo.move_mouse(x, y, Coordinate::Abs).map_err(ierr)
        }

        fn button(&mut self, button: MouseButton, down: bool) -> Result<(), InputError> {
            let b = match button {
                MouseButton::Left => Button::Left,
                MouseButton::Right => Button::Right,
                MouseButton::Middle => Button::Middle,
                MouseButton::Back => Button::Back,
                MouseButton::Forward => Button::Forward,
            };
            self.enigo.button(b, dir(down)).map_err(ierr)
        }

        fn scroll(&mut self, dx: f32, dy: f32) -> Result<(), InputError> {
            let (ux, uy) = self.wheel.push(dx, dy);
            #[cfg(target_os = "macos")]
            {
                if uy != 0 {
                    self.enigo.smooth_scroll(uy, Axis::Vertical).map_err(ierr)?;
                }
                if ux != 0 {
                    self.enigo.smooth_scroll(ux, Axis::Horizontal).map_err(ierr)?;
                }
            }
            #[cfg(not(target_os = "macos"))]
            {
                if uy != 0 {
                    self.enigo.scroll(uy, Axis::Vertical).map_err(ierr)?;
                }
                if ux != 0 {
                    self.enigo.scroll(ux, Axis::Horizontal).map_err(ierr)?;
                }
            }
            Ok(())
        }

        #[cfg(target_os = "macos")]
        fn key(&mut self, code: &str, down: bool) -> Result<bool, InputError> {
            use crate::keymap::{MacKey, MediaKey, mac_key};
            match mac_key(code) {
                Some(MacKey::Code(kc)) => self.enigo.raw(kc, dir(down)).map_err(ierr)?,
                Some(MacKey::Media(m)) => {
                    let k = match m {
                        MediaKey::VolumeUp => enigo::Key::VolumeUp,
                        MediaKey::VolumeDown => enigo::Key::VolumeDown,
                        MediaKey::Mute => enigo::Key::VolumeMute,
                        MediaKey::PlayPause => enigo::Key::MediaPlayPause,
                        MediaKey::NextTrack => enigo::Key::MediaNextTrack,
                        MediaKey::PrevTrack => enigo::Key::MediaPrevTrack,
                        MediaKey::Eject => enigo::Key::Eject,
                    };
                    self.enigo.key(k, dir(down)).map_err(ierr)?
                }
                None => return Ok(false),
            }
            Ok(true)
        }

        #[cfg(not(target_os = "macos"))]
        fn key(&mut self, code: &str, down: bool) -> Result<bool, InputError> {
            match crate::keymap::x11_keysym(code) {
                Some(sym) => {
                    self.enigo.key(enigo::Key::Other(sym), dir(down)).map_err(ierr)?;
                    Ok(true)
                }
                None => Ok(false),
            }
        }

        fn text(&mut self, text: &str) -> Result<(), InputError> {
            self.enigo.text(text).map_err(ierr)
        }
    }
}

#[cfg(windows)]
mod platform {
    //! Windows: `SendInput` directly (absolute moves across the whole virtual
    //! desktop, scan codes with the extended flag, high-resolution wheel).

    use std::mem::size_of;

    use kr_media::DesktopRect;
    use kr_proto::session::MouseButton;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
        KEYEVENTF_SCANCODE, KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_HWHEEL, MOUSEEVENTF_LEFTDOWN,
        MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE,
        MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_VIRTUALDESK, MOUSEEVENTF_WHEEL,
        MOUSEEVENTF_XDOWN, MOUSEEVENTF_XUP, MOUSEINPUT, SendInput,
    };

    use super::Backend;
    use crate::InputError;
    use crate::coords::{WheelAccumulator, to_windows_absolute};
    use crate::keymap::{WinKey, windows_key};

    const XBUTTON1: u32 = 1;
    const XBUTTON2: u32 = 2;
    const VK_RETURN: u16 = 0x0D;
    const VK_TAB: u16 = 0x09;
    /// WHEEL_DELTA (120) per 100 CSS px.
    const PX_PER_WHEEL_UNIT: f64 = 100.0 / 120.0;

    pub(crate) struct WinBackend {
        wheel: WheelAccumulator,
    }

    pub(crate) fn open() -> Result<WinBackend, InputError> {
        Ok(WinBackend { wheel: WheelAccumulator::new(PX_PER_WHEEL_UNIT) })
    }

    fn mouse(flags: u32, data: i32, dx: i32, dy: i32) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT { dx, dy, mouseData: data as u32, dwFlags: flags, time: 0, dwExtraInfo: 0 },
            },
        }
    }

    fn keyboard(vk: u16, scan: u16, flags: u32) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, wScan: scan, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
        }
    }

    fn send(inputs: &[INPUT]) -> Result<(), InputError> {
        if inputs.is_empty() {
            return Ok(());
        }
        // SAFETY: pointer/length describe a valid slice of INPUT structs.
        let sent = unsafe { SendInput(inputs.len() as u32, inputs.as_ptr(), size_of::<INPUT>() as i32) };
        if sent as usize == inputs.len() {
            Ok(())
        } else {
            Err(InputError::Inject("SendInput was blocked (UIPI, secure desktop or UAC prompt?)".into()))
        }
    }

    impl Backend for WinBackend {
        fn move_to(&mut self, x: i32, y: i32, vd: DesktopRect) -> Result<(), InputError> {
            let (ax, ay) = to_windows_absolute(x, y, &vd);
            send(&[mouse(MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK, 0, ax, ay)])
        }

        fn button(&mut self, button: MouseButton, down: bool) -> Result<(), InputError> {
            let (flags, data) = match (button, down) {
                (MouseButton::Left, true) => (MOUSEEVENTF_LEFTDOWN, 0),
                (MouseButton::Left, false) => (MOUSEEVENTF_LEFTUP, 0),
                (MouseButton::Right, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
                (MouseButton::Right, false) => (MOUSEEVENTF_RIGHTUP, 0),
                (MouseButton::Middle, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
                (MouseButton::Middle, false) => (MOUSEEVENTF_MIDDLEUP, 0),
                (MouseButton::Back, true) => (MOUSEEVENTF_XDOWN, XBUTTON1),
                (MouseButton::Back, false) => (MOUSEEVENTF_XUP, XBUTTON1),
                (MouseButton::Forward, true) => (MOUSEEVENTF_XDOWN, XBUTTON2),
                (MouseButton::Forward, false) => (MOUSEEVENTF_XUP, XBUTTON2),
            };
            send(&[mouse(flags, data as i32, 0, 0)])
        }

        fn scroll(&mut self, dx: f32, dy: f32) -> Result<(), InputError> {
            let (ux, uy) = self.wheel.push(dx, dy);
            let mut v = Vec::with_capacity(2);
            if uy != 0 {
                // Positive WHEEL data scrolls up; browser dy > 0 means down.
                v.push(mouse(MOUSEEVENTF_WHEEL, -uy, 0, 0));
            }
            if ux != 0 {
                v.push(mouse(MOUSEEVENTF_HWHEEL, ux, 0, 0));
            }
            send(&v)
        }

        fn key(&mut self, code: &str, down: bool) -> Result<bool, InputError> {
            let up = if down { 0 } else { KEYEVENTF_KEYUP };
            let input = match windows_key(code) {
                Some(WinKey::Scan { code, extended }) => {
                    let ext = if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
                    keyboard(0, code as u16, KEYEVENTF_SCANCODE | ext | up)
                }
                Some(WinKey::Vk(vk)) => {
                    // Media/browser VKs are E0-prefixed keys.
                    let ext = if vk >= 0xA6 { KEYEVENTF_EXTENDEDKEY } else { 0 };
                    keyboard(vk, 0, ext | up)
                }
                None => return Ok(false),
            };
            send(&[input])?;
            Ok(true)
        }

        fn text(&mut self, text: &str) -> Result<(), InputError> {
            let mut v = Vec::with_capacity(text.len() * 2);
            let mut buf = [0u16; 2];
            for c in text.chars() {
                match c {
                    '\n' => {
                        v.push(keyboard(VK_RETURN, 0, 0));
                        v.push(keyboard(VK_RETURN, 0, KEYEVENTF_KEYUP));
                    }
                    '\t' => {
                        v.push(keyboard(VK_TAB, 0, 0));
                        v.push(keyboard(VK_TAB, 0, KEYEVENTF_KEYUP));
                    }
                    '\r' => {}
                    _ => {
                        for unit in c.encode_utf16(&mut buf) {
                            v.push(keyboard(0, *unit, KEYEVENTF_UNICODE));
                            v.push(keyboard(0, *unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
                        }
                    }
                }
            }
            send(&v)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use kr_media::{DesktopRect, DisplayLayout};

    use super::*;

    #[derive(Debug, Clone, PartialEq)]
    enum Call {
        Move(i32, i32),
        Button(MouseButton, bool),
        Scroll(f32, f32),
        Key(String, bool),
        Text(String),
    }

    #[derive(Clone, Default)]
    struct Recorder(Arc<Mutex<Vec<Call>>>);

    impl Recorder {
        fn take(&self) -> Vec<Call> {
            std::mem::take(&mut *self.0.lock().unwrap())
        }
    }

    impl Recorder {
        fn snapshot(&self) -> Vec<Call> {
            self.0.lock().unwrap().clone()
        }
        fn has(&self, c: &Call) -> bool {
            self.0.lock().unwrap().contains(c)
        }
    }

    /// A latch the fake backend waits on, to simulate a slow OS call.
    #[derive(Clone, Default)]
    struct Gate(Arc<(Mutex<bool>, Condvar)>);

    impl Gate {
        fn open(&self) {
            *self.0.0.lock().unwrap() = true;
            self.0.1.notify_all();
        }
        fn wait(&self) {
            let g = self.0.0.lock().unwrap();
            let _ = self.0.1.wait_timeout_while(g, Duration::from_secs(5), |open| !*open).unwrap();
        }
    }

    /// Records calls instead of touching the OS. Knows a few key codes.
    /// Text starting with "block" waits on the gate (a slow injection).
    struct MockBackend(Recorder, Option<Gate>);

    impl Backend for MockBackend {
        fn move_to(&mut self, x: i32, y: i32, _vd: DesktopRect) -> Result<(), InputError> {
            self.0.0.lock().unwrap().push(Call::Move(x, y));
            Ok(())
        }
        fn button(&mut self, b: MouseButton, down: bool) -> Result<(), InputError> {
            self.0.0.lock().unwrap().push(Call::Button(b, down));
            Ok(())
        }
        fn scroll(&mut self, dx: f32, dy: f32) -> Result<(), InputError> {
            self.0.0.lock().unwrap().push(Call::Scroll(dx, dy));
            Ok(())
        }
        fn key(&mut self, code: &str, down: bool) -> Result<bool, InputError> {
            if crate::keymap::mac_key(code).is_none() {
                return Ok(false);
            }
            self.0.0.lock().unwrap().push(Call::Key(code.into(), down));
            Ok(true)
        }
        fn text(&mut self, text: &str) -> Result<(), InputError> {
            self.0.0.lock().unwrap().push(Call::Text(text.into()));
            if let (true, Some(g)) = (text.starts_with("block"), &self.1) {
                g.wait();
            }
            Ok(())
        }
    }

    fn layouts() -> Vec<DisplayLayout> {
        vec![
            // Retina primary: 3024x1964 px, 1512x982 pt.
            DisplayLayout {
                index: 0,
                id: 1,
                bounds: DesktopRect { x: 0, y: 0, width: 1512, height: 982 },
                pixel_width: 3024,
                pixel_height: 1964,
                scale: 2.0,
                primary: true,
            },
            // External 1080p to the left.
            DisplayLayout {
                index: 1,
                id: 2,
                bounds: DesktopRect { x: -1920, y: 0, width: 1920, height: 1080 },
                pixel_width: 1920,
                pixel_height: 1080,
                scale: 1.0,
                primary: false,
            },
        ]
    }

    fn core() -> (Core<MockBackend>, Recorder) {
        let rec = Recorder::default();
        let r2 = rec.clone();
        let core = Core::new(Box::new(move || Ok(MockBackend(r2.clone(), None))), Box::new(|| Ok(layouts())));
        (core, rec)
    }

    #[test]
    fn maps_to_logical_points_per_display() {
        let (mut c, rec) = core();
        c.handle(0, InputEvent::MouseMove { x: 0.5, y: 0.5 });
        c.handle(1, InputEvent::MouseMove { x: 0.0, y: 1.0 });
        c.handle(7, InputEvent::MouseMove { x: 0.5, y: 0.5 }); // unknown display: ignored
        c.handle(0, InputEvent::MouseMove { x: f32::NAN, y: 0.5 }); // garbage: ignored
        assert_eq!(rec.take(), vec![Call::Move(756, 491), Call::Move(-1920, 1079)]);
    }

    #[test]
    fn button_moves_first_and_tracks_held() {
        let (mut c, rec) = core();
        c.handle(0, InputEvent::MouseButton { button: MouseButton::Left, down: true, x: 0.1, y: 0.1 });
        c.handle(0, InputEvent::MouseButton { button: MouseButton::Back, down: true, x: 0.1, y: 0.1 });
        c.handle(0, InputEvent::MouseButton { button: MouseButton::Back, down: false, x: 0.1, y: 0.1 });
        assert_eq!(
            rec.take(),
            vec![
                Call::Move(151, 98),
                Call::Button(MouseButton::Left, true),
                Call::Move(151, 98),
                Call::Button(MouseButton::Back, true),
                Call::Move(151, 98),
                Call::Button(MouseButton::Back, false),
            ]
        );
        assert_eq!(c.held().1, vec![MouseButton::Left]);
    }

    #[test]
    fn release_all_releases_keys_in_reverse_and_buttons() {
        let (mut c, rec) = core();
        for code in ["ShiftLeft", "MetaLeft", "KeyA"] {
            c.handle(0, InputEvent::Key { code: code.into(), down: true });
        }
        c.handle(0, InputEvent::Key { code: "KeyA".into(), down: true }); // auto-repeat
        c.handle(0, InputEvent::Key { code: "KeyA".into(), down: false });
        c.handle(0, InputEvent::Key { code: "NoSuchKey".into(), down: true }); // unmapped: not held
        c.handle(0, InputEvent::MouseButton { button: MouseButton::Right, down: true, x: 0.0, y: 0.0 });
        assert_eq!(c.held().0, vec!["ShiftLeft".to_string(), "MetaLeft".to_string()]);
        rec.take();

        c.handle(0, InputEvent::ReleaseAll);
        assert_eq!(
            rec.take(),
            vec![
                Call::Key("MetaLeft".into(), false),
                Call::Key("ShiftLeft".into(), false),
                Call::Button(MouseButton::Right, false),
            ]
        );
        assert_eq!(c.held(), (vec![], vec![]));
        c.release_all();
        assert!(rec.take().is_empty(), "second release_all is a no-op");
    }

    #[test]
    fn malformed_key_codes_and_text_are_sanitised() {
        let (mut c, rec) = core();
        c.handle(0, InputEvent::Key { code: "Key A; rm -rf".into(), down: true });
        c.handle(0, InputEvent::Key { code: "K".repeat(100), down: true });
        c.handle(0, InputEvent::Text { text: "hi\u{0007}\nthere\u{0000}".into() });
        c.handle(0, InputEvent::Text { text: "x".repeat(10_000) });
        c.handle(0, InputEvent::Text { text: "\u{0001}".into() });
        let calls = rec.take();
        assert_eq!(calls[0], Call::Text("hi\nthere".into()));
        assert_eq!(calls[1], Call::Text("x".repeat(MAX_TEXT_CHARS)));
        assert_eq!(calls.len(), 2);
    }

    #[test]
    fn wheel_passes_pixel_deltas() {
        let (mut c, rec) = core();
        c.handle(0, InputEvent::Wheel { dx: 0.0, dy: 120.0 });
        assert_eq!(rec.take(), vec![Call::Scroll(0.0, 120.0)]);
    }

    #[test]
    fn backend_failure_drops_events_and_retries_later() {
        let attempts = Arc::new(Mutex::new(0));
        let a2 = attempts.clone();
        let mut c: Core<MockBackend> = Core::new(
            Box::new(move || {
                *a2.lock().unwrap() += 1;
                Err(InputError::PermissionDenied)
            }),
            Box::new(|| Ok(layouts())),
        );
        c.handle(0, InputEvent::Key { code: "KeyA".into(), down: true });
        c.handle(0, InputEvent::Key { code: "KeyB".into(), down: true });
        assert_eq!(*attempts.lock().unwrap(), 1, "retry is rate limited");
        assert_eq!(c.held(), (vec![], vec![]), "nothing injected => nothing held");
        assert!(c.backend_mut().is_none());
    }

    fn wait_until(what: &str, mut cond: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !cond() {
            assert!(Instant::now() < deadline, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn key(code: &str, down: bool) -> InputEvent {
        InputEvent::Key { code: code.into(), down }
    }

    fn text(t: &str) -> InputEvent {
        InputEvent::Text { text: t.into() }
    }

    /// Injector over the fake backend (text starting with "block" waits on the gate).
    fn fake_injector() -> (Injector, Recorder, Gate) {
        let rec = Recorder::default();
        let gate = Gate::default();
        let (r, g) = (rec.clone(), gate.clone());
        let factory = Box::new(move || Ok(MockBackend(r.clone(), Some(g.clone()))));
        let inj = Injector::spawn_with(factory, Box::new(|| Ok(layouts()))).unwrap();
        (inj, rec, gate)
    }

    /// Like [`fake_injector`], with the worker stuck inside a slow
    /// `Text("block")` injection (after `before` events) until the gate opens.
    fn blocked_injector(before: Vec<InputEvent>) -> (Injector, Recorder, Gate) {
        let (inj, rec, gate) = fake_injector();
        for ev in before {
            inj.try_inject(0, ev).unwrap();
        }
        inj.try_inject(0, text("block")).unwrap();
        wait_until("worker to start the slow injection", || rec.has(&Call::Text("block".into())));
        (inj, rec, gate)
    }

    #[test]
    fn cancel_pending_discards_backlog_and_releases_first() {
        let (inj, rec, gate) = blocked_injector(vec![key("ShiftLeft", true)]);
        for i in 0..100 {
            inj.try_inject(0, text(&format!("t{i}"))).unwrap();
            inj.try_inject(0, key("KeyA", i % 2 == 0)).unwrap();
        }
        assert_eq!(inj.queued_len(), 200);
        inj.cancel_pending();
        assert_eq!(inj.queued_len(), 0, "backlog dropped immediately");
        inj.try_inject(0, text("after")).unwrap();
        gate.open();
        wait_until("post-cancel event", || rec.has(&Call::Text("after".into())));
        assert_eq!(
            rec.snapshot(),
            vec![
                Call::Key("ShiftLeft".into(), true),
                Call::Text("block".into()), // in flight when cancelled
                Call::Key("ShiftLeft".into(), false),
                Call::Text("after".into()),
            ]
        );
    }

    #[test]
    fn cancel_pending_stops_long_text_between_chunks() {
        let (inj, rec, gate) = fake_injector();
        // The first 64-char chunk starts with "block", so it blocks in the backend.
        inj.try_inject(0, InputEvent::Text { text: format!("block{}", "x".repeat(4000)) }).unwrap();
        wait_until("first chunk", || !rec.snapshot().is_empty());
        inj.cancel_pending();
        inj.try_inject(0, text("after")).unwrap();
        gate.open();
        wait_until("post-cancel event", || rec.has(&Call::Text("after".into())));
        let calls = rec.snapshot();
        assert_eq!(calls.len(), 2, "{calls:?}");
        assert!(matches!(&calls[0], Call::Text(t) if t.chars().count() == TEXT_CHUNK_CHARS));
        assert_eq!(calls[1], Call::Text("after".into()));
    }

    #[test]
    fn release_all_jumps_the_queue_but_keeps_events() {
        let (inj, rec, gate) = blocked_injector(vec![key("ControlLeft", true)]);
        for i in 1..=5 {
            inj.try_inject(0, text(&format!("t{i}"))).unwrap();
        }
        inj.release_all();
        gate.open();
        wait_until("queued events", || rec.has(&Call::Text("t5".into())));
        let mut expected = vec![
            Call::Key("ControlLeft".into(), true),
            Call::Text("block".into()),
            Call::Key("ControlLeft".into(), false),
        ];
        expected.extend((1..=5).map(|i| Call::Text(format!("t{i}"))));
        assert_eq!(rec.snapshot(), expected);
    }

    #[test]
    fn queue_is_bounded_by_events_and_text_bytes() {
        let (inj, _rec, gate) = blocked_injector(vec![]);
        for i in 0..MAX_QUEUED_EVENTS {
            inj.try_inject(0, key("KeyA", i % 2 == 0)).unwrap();
        }
        assert!(matches!(inj.try_inject(0, key("KeyB", true)), Err(InputError::QueueFull)));
        assert!(matches!(inj.try_inject(0, InputEvent::MouseMove { x: 0.5, y: 0.5 }), Err(InputError::QueueFull)));
        inj.inject(0, key("KeyB", true)); // dropped silently
        assert_eq!(inj.queued_len(), MAX_QUEUED_EVENTS);

        inj.cancel_pending();
        // A huge Text is truncated to 4096 chars before it is queued.
        inj.try_inject(0, InputEvent::Text { text: "y".repeat(1 << 20) }).unwrap();
        let per_event = MAX_TEXT_CHARS; // ASCII: 1 byte per char
        let fits = MAX_QUEUED_TEXT_BYTES / per_event;
        for _ in 1..fits {
            inj.try_inject(0, InputEvent::Text { text: "z".repeat(per_event) }).unwrap();
        }
        assert!(matches!(inj.try_inject(0, text("one more byte")), Err(InputError::QueueFull)));
        assert_eq!(inj.queued_len(), fits);
        gate.open();
    }

    #[test]
    fn coalesces_moves_and_wheel() {
        let (inj, rec, gate) = blocked_injector(vec![]);
        for i in 0..50 {
            inj.try_inject(0, InputEvent::MouseMove { x: i as f32 / 100.0, y: 0.0 }).unwrap();
        }
        for _ in 0..5 {
            inj.try_inject(0, InputEvent::Wheel { dx: 0.0, dy: 10.0 }).unwrap();
        }
        inj.try_inject(0, InputEvent::Wheel { dx: f32::NAN, dy: 1.0 }).unwrap();
        inj.try_inject(0, key("KeyA", true)).unwrap();
        for _ in 0..2 {
            inj.try_inject(0, InputEvent::Wheel { dx: 3.0, dy: 0.0 }).unwrap();
        }
        inj.try_inject(1, InputEvent::MouseMove { x: 0.0, y: 0.0 }).unwrap();
        assert_eq!(inj.queued_len(), 5);
        gate.open();
        wait_until("last move", || rec.has(&Call::Move(-1920, 0)));
        assert_eq!(
            rec.snapshot(),
            vec![
                Call::Text("block".into()),
                Call::Move(740, 0), // 0.49 * 1512
                Call::Scroll(0.0, 51.0),
                Call::Key("KeyA".into(), true),
                Call::Scroll(6.0, 0.0),
                Call::Move(-1920, 0),
            ]
        );
    }

    #[test]
    fn drop_does_not_wait_for_backlog_and_releases() {
        let (inj, rec, gate) = blocked_injector(vec![key("ShiftLeft", true)]);
        for i in 0..MAX_QUEUED_EVENTS - 1 {
            inj.try_inject(0, text(&format!("t{i}"))).unwrap();
        }
        let shared = inj.shared.clone();
        let t = Instant::now();
        drop(inj);
        assert!(t.elapsed() < Duration::from_millis(50), "drop blocked for {:?}", t.elapsed());
        gate.open();
        wait_until("worker exit", || !shared.alive.load(SeqCst));
        assert_eq!(
            rec.snapshot(),
            vec![Call::Key("ShiftLeft".into(), true), Call::Text("block".into()), Call::Key("ShiftLeft".into(), false)]
        );
    }

    #[test]
    fn injector_is_send_and_sync() {
        fn check<T: Send + Sync>() {}
        check::<Injector>();
    }

    #[test]
    fn text_helpers() {
        assert_eq!(truncate_chars("héllo".into(), 2), "hé");
        assert_eq!(truncate_chars("ab".into(), 5), "ab");
        let mut padded = String::with_capacity(1 << 20);
        padded.push('a');
        assert!(truncate_chars(padded, 5).capacity() < 64, "excess capacity released");
        let parts: Vec<&str> = char_chunks("ééééé", 2).collect();
        assert_eq!(parts, vec!["éé", "éé", "é"]);
        assert_eq!(char_chunks("", 3).count(), 0);
    }
}
