//! Linux: which way input goes.
//!
//! * Wayland with the RemoteDesktop portal (KDE Plasma, GNOME): through the
//!   session that shares the screen ([`kr_media::portal`]). Nothing is sent
//!   while the screen isn't shared.
//! * X11, and Wayland desktops without that portal: XTest through enigo. On
//!   such a Wayland desktop it reaches only the programs that still use X11.

use kr_media::{DesktopRect, DisplayLayout, MediaError, portal};
use kr_proto::session::MouseButton;
use tracing::debug;

use crate::InputError;
use crate::coords::WheelAccumulator;
use crate::injector::{Backend, platform};
use crate::keymap::{char_keysym, evdev_key};

pub(crate) struct LinuxBackend {
    portal: PortalBackend,
    /// Opened when first needed.
    x11: Option<platform::EnigoBackend>,
}

pub(crate) fn open() -> Result<LinuxBackend, InputError> {
    let portal = PortalBackend { wheel: WheelAccumulator::new(100.0), said_not_allowed: false };
    let x11 = if portal::supported() { None } else { Some(platform::open()?) };
    Ok(LinuxBackend { portal, x11 })
}

/// Which way an event goes now.
enum Way<'a> {
    Portal(&'a mut PortalBackend),
    X11(&'a mut platform::EnigoBackend),
}

impl LinuxBackend {
    /// Asked for every event: the portal can appear after the app has started.
    fn way(&mut self) -> Result<Way<'_>, InputError> {
        if portal::supported() {
            return Ok(Way::Portal(&mut self.portal));
        }
        if self.x11.is_none() {
            self.x11 = Some(platform::open()?);
        }
        self.x11.as_mut().map(Way::X11).ok_or_else(|| InputError::Unavailable("X11".into()))
    }
}

/// Where the screens are. On Wayland only the shared ones, and none before the
/// user has chosen: a guess would put the first click in the wrong place.
pub(crate) fn layouts() -> Result<Vec<DisplayLayout>, MediaError> {
    if portal::supported() && portal::current().is_none() {
        return Ok(Vec::new());
    }
    kr_media::display_layout()
}

pub(crate) struct PortalBackend {
    wheel: WheelAccumulator,
    said_not_allowed: bool,
}

#[derive(Clone, Copy)]
enum Need {
    Pointer,
    Keyboard,
}

impl PortalBackend {
    /// Run `f` on the session in use. No session, or the user shared the screen
    /// without the mouse or keyboard: nothing happens.
    fn with(
        &mut self,
        need: Need,
        f: impl FnOnce(&portal::PortalSession) -> Result<(), MediaError>,
    ) -> Result<(), InputError> {
        let Some(session) = portal::current() else {
            debug!("input dropped: the screen isn't shared");
            return Ok(());
        };
        let (pointer, keyboard) = session.allows_input();
        let allowed = match need {
            Need::Pointer => pointer,
            Need::Keyboard => keyboard,
        };
        if !allowed {
            if !std::mem::replace(&mut self.said_not_allowed, true) {
                tracing::warn!(pointer, keyboard, "the user shared the screen without letting it be controlled");
            }
            return Ok(());
        }
        f(&session).map_err(|e| InputError::Inject(e.to_string()))
    }
}

/// `BTN_*` in `linux/input-event-codes.h`.
fn button_code(button: MouseButton) -> i32 {
    match button {
        MouseButton::Left => 0x110,
        MouseButton::Right => 0x111,
        MouseButton::Middle => 0x112,
        MouseButton::Back => 0x113,
        MouseButton::Forward => 0x114,
    }
}

impl Backend for LinuxBackend {
    fn move_to(&mut self, x: i32, y: i32, vd: DesktopRect) -> Result<(), InputError> {
        match self.way()? {
            Way::Portal(p) => p.with(Need::Pointer, |s| s.pointer_to(x, y)),
            Way::X11(b) => b.move_to(x, y, vd),
        }
    }

    fn button(&mut self, button: MouseButton, down: bool) -> Result<(), InputError> {
        match self.way()? {
            Way::Portal(p) => p.with(Need::Pointer, |s| s.button(button_code(button), down)),
            Way::X11(b) => b.button(button, down),
        }
    }

    fn scroll(&mut self, dx: f32, dy: f32) -> Result<(), InputError> {
        match self.way()? {
            Way::Portal(p) => {
                let (x, y) = p.wheel.push(dx, dy);
                p.with(Need::Pointer, |s| s.wheel(x, y))
            }
            Way::X11(b) => b.scroll(dx, dy),
        }
    }

    fn key(&mut self, code: &str, down: bool) -> Result<bool, InputError> {
        match self.way()? {
            Way::Portal(p) => {
                let Some(key) = evdev_key(code) else { return Ok(false) };
                p.with(Need::Keyboard, |s| s.key(key as i32, down)).map(|()| true)
            }
            Way::X11(b) => b.key(code, down),
        }
    }

    fn text(&mut self, text: &str) -> Result<(), InputError> {
        match self.way()? {
            Way::Portal(p) => p.with(Need::Keyboard, |s| {
                text.chars().filter_map(char_keysym).try_for_each(|sym| s.keysym(sym as i32))
            }),
            Way::X11(b) => b.text(text),
        }
    }
}
