//! C interface for iOS; `include/kr_mobile.h` declares it. Strings are UTF-8
//! and NUL-terminated. Returned strings belong to the caller, who frees them
//! with [`kr_free`]. Every function may be called from any thread, and before
//! [`kr_start`], when it does nothing.

use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use crate::app;
use crate::touch::Layout;

/// Everything the view needs for one display refresh.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct KrFrame {
    /// Number of the session; tiles of another one are worthless.
    pub epoch: u32,
    /// Remote screen in pixels; 0 before the first picture.
    pub width: u32,
    pub height: u32,
    /// Grows when any tile changed.
    pub generation: u64,
    /// See [`crate::touch::Layout`].
    pub layout: Layout,
}

/// A panic must not cross into Swift: log it (the default hook does) and
/// answer with `T::default()`.
fn guard<T: Default>(run: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_default()
}

/// # Safety
/// `s` is null or a NUL-terminated string.
unsafe fn text(s: *const c_char) -> String {
    if s.is_null() {
        return String::new();
    }
    // SAFETY: not null, and NUL-terminated by the caller's contract.
    unsafe { CStr::from_ptr(s) }.to_string_lossy().into_owned()
}

fn give(s: Option<String>) -> *mut c_char {
    s.and_then(|s| CString::new(s).ok()).map_or(std::ptr::null_mut(), CString::into_raw)
}

/// Start with a JSON configuration (`app::Config`).
///
/// # Safety
/// `config` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kr_start(config: *const c_char) -> bool {
    // SAFETY: passed on from the caller.
    let config = unsafe { text(config) };
    guard(|| crate::start(&config))
}

/// Run a command; the reply is `{"ok": …}` or `{"error": "code"}`.
///
/// # Safety
/// Both arguments are null or NUL-terminated strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kr_call(name: *const c_char, args: *const c_char) -> *mut c_char {
    // SAFETY: passed on from the caller.
    let (name, args) = unsafe { (text(name), text(args)) };
    give(guard(|| Some(crate::call(&name, &args))))
}

/// Wait up to `timeout_ms` for a state newer than revision `seen`; null when there is none.
#[unsafe(no_mangle)]
pub extern "C" fn kr_next_state(seen: u64, timeout_ms: u32) -> *mut c_char {
    give(guard(|| crate::next_state(seen, Duration::from_millis(timeout_ms.into()))))
}

/// Text copied on the other computer, once; null when there is none.
#[unsafe(no_mangle)]
pub extern "C" fn kr_take_clipboard() -> *mut c_char {
    give(guard(|| app().and_then(|a| a.take_clipboard())))
}

/// # Safety
/// `s` is null or came from this library and hasn't been freed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kr_free(s: *mut c_char) {
    if !s.is_null() {
        // SAFETY: made by `CString::into_raw` in `give`.
        drop(unsafe { CString::from_raw(s) });
    }
}

/// Call once per display refresh with the view's size in points and a
/// monotonic time in ms. `false` without a session.
///
/// # Safety
/// `out` is null or points to a writable `KrFrame`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kr_frame(width: f32, height: f32, now: f64, out: *mut KrFrame) -> bool {
    let frame = guard(|| app().and_then(|a| a.frame((width, height), now)));
    let Some((epoch, info, layout)) = frame.filter(|_| !out.is_null()) else {
        return false;
    };
    let frame = KrFrame { epoch, width: info.width, height: info.height, generation: info.generation, layout };
    // SAFETY: not null, and writable by the caller's contract.
    unsafe { out.write(frame) };
    true
}

/// Copy a 512-pixel tile that is newer than `seen` into `out` as RGBA rows.
/// Returns its generation, or 0 when nothing was copied.
///
/// # Safety
/// `out` is null or points to `len` writable bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kr_screen_tile(epoch: u32, index: u32, seen: u64, out: *mut u8, len: usize) -> u64 {
    if out.is_null() {
        return 0;
    }
    // SAFETY: not null, and `len` writable bytes by the caller's contract.
    let out = unsafe { std::slice::from_raw_parts_mut(out, len) };
    guard(|| crate::screen_tile(epoch, index, seen, out))
}

/// A finger at (`x`, `y`) points. `phase`: 0 down, 1 move, 2 up, 3 cancel.
#[unsafe(no_mangle)]
pub extern "C" fn kr_touch(phase: i32, id: i64, x: f32, y: f32, now: f64) {
    guard(|| crate::touch(false, phase, id, x, y, now));
}

/// The same for a finger on the pad.
#[unsafe(no_mangle)]
pub extern "C" fn kr_pad(phase: i32, id: i64, x: f32, y: f32, now: f64) {
    guard(|| crate::touch(true, phase, id, x, y, now));
}

/// Zoom out to the whole remote screen.
#[unsafe(no_mangle)]
pub extern "C" fn kr_show_all() {
    guard(|| {
        if let Some(a) = app() {
            a.show_all()
        }
    });
}

/// Type text; `modifiers` is empty or a chord such as `ControlLeft`.
///
/// # Safety
/// Both arguments are null or NUL-terminated strings.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kr_type(typed: *const c_char, modifiers: *const c_char) {
    // SAFETY: passed on from the caller.
    let (typed, modifiers) = unsafe { (text(typed), text(modifiers)) };
    guard(|| crate::type_text(&typed, &modifiers));
}

/// Press or release one key of a hardware keyboard.
///
/// # Safety
/// `code` is null or a NUL-terminated string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn kr_key(code: *const c_char, down: bool) {
    // SAFETY: passed on from the caller.
    let code = unsafe { text(code) };
    guard(|| crate::key(&code, down));
}

/// Release everything held, e.g. when the view loses focus.
#[unsafe(no_mangle)]
pub extern "C" fn kr_release_all() {
    guard(crate::release_all);
}
