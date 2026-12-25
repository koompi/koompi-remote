//! The same interface as [`crate::ffi`] for Kotlin: `object KrCore` in
//! `apps/mobile/modules/remote/android/KrCore.kt`. The parameters' order
//! matters there: see its comment.

use std::ffi::{CString, c_char, c_int};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use jni::JNIEnv;
use jni::objects::{JByteBuffer, JFloatArray, JLongArray, JObject, JString};
use jni::sys::{jboolean, jdouble, jfloat, jint, jlong, jstring};

use crate::app;

fn guard<T: Default>(run: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(run)).unwrap_or_default()
}

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

/// An error line in Android's log. Panics end up here: Android drops stderr.
fn log(message: &str) {
    const ERROR: c_int = 6;
    if let Ok(text) = CString::new(message) {
        // SAFETY: both strings end in NUL and outlive the call.
        unsafe { __android_log_write(ERROR, c"KoompiRemote".as_ptr(), text.as_ptr()) };
    }
}

fn text(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(Into::into).unwrap_or_default()
}

fn give(env: &mut JNIEnv, s: Option<String>) -> jstring {
    s.and_then(|s| env.new_string(s).ok()).map_or(std::ptr::null_mut(), JString::into_raw)
}

#[unsafe(no_mangle)]
extern "system" fn Java_exact_local_remote_KrCore_start(mut env: JNIEnv, _: JObject, config: JString) -> jboolean {
    let config = text(&mut env, &config);
    std::panic::set_hook(Box::new(|panic| log(&panic.to_string())));
    guard(|| crate::start(&config)).into()
}

#[unsafe(no_mangle)]
extern "system" fn Java_exact_local_remote_KrCore_call(
    mut env: JNIEnv,
    _: JObject,
    name: JString,
    args: JString,
) -> jstring {
    let (name, args) = (text(&mut env, &name), text(&mut env, &args));
    let reply = guard(|| Some(crate::call(&name, &args)));
    give(&mut env, reply)
}

#[unsafe(no_mangle)]
extern "system" fn Java_exact_local_remote_KrCore_nextState(
    mut env: JNIEnv,
    _: JObject,
    timeout_ms: jint,
    seen: jlong,
) -> jstring {
    let timeout = Duration::from_millis(timeout_ms.max(0) as u64);
    let state = guard(|| crate::next_state(seen.max(0) as u64, timeout));
    give(&mut env, state)
}

#[unsafe(no_mangle)]
extern "system" fn Java_exact_local_remote_KrCore_takeClipboard(mut env: JNIEnv, _: JObject) -> jstring {
    let copied = guard(|| app().and_then(|a| a.take_clipboard()));
    give(&mut env, copied)
}

/// `sizes` gets epoch, width, height, generation, holds, taps and clicks; `place` gets
/// scale, x, y, pointer x, pointer y and 1 when the pointer is shown.
#[unsafe(no_mangle)]
extern "system" fn Java_exact_local_remote_KrCore_frame(
    env: JNIEnv,
    _: JObject,
    now: jdouble,
    width: jfloat,
    height: jfloat,
    place: JFloatArray,
    sizes: JLongArray,
) -> jboolean {
    let Some((epoch, i, l)) = guard(|| app().and_then(|a| a.frame((width, height), now))) else {
        return 0;
    };
    let generation = i.generation as jlong;
    let counts = [l.holds.into(), l.taps.into(), l.clicks.into()];
    let numbers = [epoch.into(), i.width.into(), i.height.into(), generation, counts[0], counts[1], counts[2]];
    let shown = if l.pointer_visible { 1.0 } else { 0.0 };
    let floats = [l.scale, l.x, l.y, l.pointer_x, l.pointer_y, shown];
    let filled = env.set_long_array_region(&sizes, 0, &numbers).and(env.set_float_array_region(&place, 0, &floats));
    filled.is_ok().into()
}

/// `out` is a direct buffer; the tile starts at its first byte.
#[unsafe(no_mangle)]
extern "system" fn Java_exact_local_remote_KrCore_screenTile(
    env: JNIEnv,
    _: JObject,
    epoch: jint,
    index: jint,
    seen: jlong,
    out: JByteBuffer,
) -> jlong {
    let (Ok(at), Ok(len)) = (env.get_direct_buffer_address(&out), env.get_direct_buffer_capacity(&out)) else {
        return 0;
    };
    if at.is_null() {
        return 0;
    }
    // SAFETY: a direct buffer's memory is valid for its capacity while the
    // caller holds `out`, and the view uses its buffer from one thread only.
    let out = unsafe { std::slice::from_raw_parts_mut(at, len) };
    guard(|| crate::screen_tile(epoch as u32, index as u32, seen.max(0) as u64, out)) as jlong
}

#[unsafe(no_mangle)]
extern "system" fn Java_exact_local_remote_KrCore_touch(
    _: JNIEnv,
    _: JObject,
    now: jdouble,
    x: jfloat,
    y: jfloat,
    phase: jint,
    id: jlong,
) {
    guard(|| crate::touch(false, phase, id, x, y, now));
}

#[unsafe(no_mangle)]
extern "system" fn Java_exact_local_remote_KrCore_pad(
    _: JNIEnv,
    _: JObject,
    now: jdouble,
    x: jfloat,
    y: jfloat,
    phase: jint,
    id: jlong,
) {
    guard(|| crate::touch(true, phase, id, x, y, now));
}

#[unsafe(no_mangle)]
extern "system" fn Java_exact_local_remote_KrCore_showAll(_: JNIEnv, _: JObject) {
    guard(|| {
        if let Some(a) = app() {
            a.show_all()
        }
    });
}

#[unsafe(no_mangle)]
extern "system" fn Java_exact_local_remote_KrCore_type(
    mut env: JNIEnv,
    _: JObject,
    typed: JString,
    modifiers: JString,
) {
    let (typed, modifiers) = (text(&mut env, &typed), text(&mut env, &modifiers));
    guard(|| crate::type_text(&typed, &modifiers));
}

#[unsafe(no_mangle)]
extern "system" fn Java_exact_local_remote_KrCore_key(mut env: JNIEnv, _: JObject, code: JString, down: jboolean) {
    let code = text(&mut env, &code);
    guard(|| crate::key(&code, down != 0));
}

#[unsafe(no_mangle)]
extern "system" fn Java_exact_local_remote_KrCore_releaseAll(_: JNIEnv, _: JObject) {
    guard(crate::release_all);
}
