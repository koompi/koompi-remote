//! KOOMPI Remote for iOS and Android: everything below the screens.
//!
//! The app is written in Contract (`apps/mobile`), its native module
//! (`apps/mobile/modules/remote`) in Swift and Kotlin. Both sit on this crate,
//! which runs the same session code as the desktop app:
//!
//! * [`app`]: commands, the state document, what the device remembers.
//! * [`state`]: the shape of that document.
//! * [`video`]: the remote screen as RGBA tiles.
//! * [`touch`]: gestures, zoom and the pointer.
//! * [`keys`]: chords and typed text.
//! * [`ffi`]: the C interface (iOS). `jni` is the same for Kotlin.
//!
//! The native side only ever calls in, from any thread. It waits for news with
//! `next_state` instead of registering callbacks, which keeps both bindings
//! small and leaves nothing for Android's shrinker to remove.

pub mod app;
pub mod ffi;
#[cfg(target_os = "android")]
mod jni;
pub mod keys;
pub mod state;
pub mod touch;
pub mod video;

use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use app::{App, Config, Failure};
use kr_session::InputEvent;
use touch::Phase;

/// One app per process; screens come and go around it.
static APP: RwLock<Option<Arc<App>>> = RwLock::new(None);

fn app() -> Option<Arc<App>> {
    APP.read().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Start the app with a JSON [`Config`]. `true` also when it already runs.
fn start(config: &str) -> bool {
    let mut slot = APP.write().unwrap_or_else(PoisonError::into_inner);
    if slot.is_some() {
        return true;
    }
    let started = serde_json::from_str::<Config>(config).map_err(|e| e.to_string()).and_then(App::start);
    match started {
        Ok(app) => {
            *slot = Some(Arc::new(app));
            true
        }
        Err(error) => {
            tracing::error!(%error, "KOOMPI Remote could not start");
            false
        }
    }
}

fn call(name: &str, args: &str) -> String {
    match app() {
        Some(app) => app.call(name, args),
        None => serde_json::to_string(&Failure { error: "not_started" }).unwrap_or_default(),
    }
}

/// Without an app this waits too, so a caller's loop never spins.
fn next_state(seen: u64, timeout: Duration) -> Option<String> {
    match app() {
        Some(app) => app.next_state(seen, timeout),
        None => {
            std::thread::sleep(timeout);
            None
        }
    }
}

/// Copy a tile if the session on screen is still number `epoch`.
fn screen_tile(epoch: u32, index: u32, seen: u64, out: &mut [u8]) -> u64 {
    match app().and_then(|a| a.screen()) {
        Some((current, screen)) if current == epoch => screen.read_tile(index, seen, out),
        _ => 0,
    }
}

/// `phase`: 0 down, 1 move, 2 up, 3 cancel.
fn touch(on_pad: bool, phase: i32, id: i64, x: f32, y: f32, now: f64) {
    let phase = match phase {
        0 => Phase::Down,
        1 => Phase::Move,
        2 => Phase::Up,
        _ => Phase::Cancel,
    };
    if let Some(app) = app() {
        app.touch(on_pad, phase, id, x, y, now);
    }
}

fn type_text(text: &str, modifiers: &str) {
    if let Some(app) = app() {
        app.input(keys::typed(text, modifiers));
    }
}

/// One key of a hardware keyboard, by W3C `KeyboardEvent.code`.
fn key(code: &str, down: bool) {
    if let Some(app) = app() {
        app.input(vec![InputEvent::Key { code: code.to_string(), down }]);
    }
}

fn release_all() {
    if let Some(app) = app() {
        app.input(vec![InputEvent::ReleaseAll]);
    }
}
