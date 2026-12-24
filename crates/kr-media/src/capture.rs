//! OS capture sources and cursor position.
//!
//! Two kinds of sources:
//! - **Push** (macOS ScreenCaptureKit, Linux Wayland PipeWire through the
//!   desktop portal, see `portal.rs`): the OS delivers
//!   a frame only when the screen changed; a forwarder thread keeps the newest
//!   one in a single slot (latest wins), so an idle screen costs nothing.
//! - **Poll** (Windows GDI, X11 `GetImage`, and the macOS fallback): one OS
//!   screenshot per tick, only while the consumer is waiting for a frame.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tracing::debug;

use crate::display::{DesktopRect, DisplayLayout, enumerate};
use crate::encoder::CapturedFrame;
use crate::permissions::screen_recording_granted;
use crate::quality::QualityPreset;
use crate::MediaError;

pub(crate) fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// A frame fresh from the OS.
pub(crate) struct Grabbed {
    pub frame: CapturedFrame,
    pub captured_ms: u64,
    /// Synchronous time spent in the OS capture call (zero for push sources).
    pub capture_time: Duration,
}

fn xerr(e: xcap::XCapError) -> MediaError {
    MediaError::Capture(e.to_string())
}

fn grab_monitor(monitor: &xcap::Monitor) -> Result<Grabbed, MediaError> {
    let t = Instant::now();
    let img = monitor.capture_image().map_err(xerr)?;
    let (width, height) = img.dimensions();
    let rgba = img.into_raw();
    if width == 0 || height == 0 || rgba.len() < width as usize * height as usize * 4 {
        return Err(MediaError::Capture(format!("capturer returned an empty {width}x{height} image")));
    }
    Ok(Grabbed { frame: CapturedFrame { width, height, rgba }, captured_ms: now_ms(), capture_time: t.elapsed() })
}

/// Capture one full-resolution frame of `display` synchronously (no change
/// detection). Useful for thumbnails and benchmarks; streaming should use
/// [`crate::start_stream`].
pub fn capture_once(display: u32) -> Result<CapturedFrame, MediaError> {
    if !screen_recording_granted() {
        return Err(MediaError::PermissionDenied);
    }
    let (monitor, _) = enumerate()?
        .into_iter()
        .find(|(_, l)| l.index == display)
        .ok_or(MediaError::InvalidDisplay(display))?;
    Ok(grab_monitor(&monitor)?.frame)
}

/// Called by push sources whenever a new frame (or the end of the stream) arrives.
pub(crate) type Waker = Box<dyn Fn() + Send + 'static>;

pub(crate) enum Source {
    Poll { monitor: xcap::Monitor },
    #[cfg(any(target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
    Push(push::PushSource),
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    Portal(crate::pipewire_stream::PipewireStream),
}

impl Source {
    /// Open the best source for `layout` at the given quality/fps.
    pub(crate) fn open(
        monitor: xcap::Monitor,
        layout: &DisplayLayout,
        preset: &QualityPreset,
        fps: u32,
        wake: Waker,
    ) -> Result<Source, MediaError> {
        if !screen_recording_granted() {
            return Err(MediaError::PermissionDenied);
        }
        #[cfg(target_os = "macos")]
        {
            // Let the compositor downscale Retina frames to points when the
            // preset's output fits in the logical size (4x fewer pixels to move).
            let (out_w, _) = preset.output_size(layout.pixel_width, layout.pixel_height);
            let logical = out_w <= layout.bounds.width && layout.bounds.width < layout.pixel_width;
            match push::PushSource::open(&monitor, fps, logical, wake) {
                Ok(p) => return Ok(Source::Push(p)),
                Err(e) => tracing::warn!(error = %e, "ScreenCaptureKit stream failed, falling back to polling"),
            }
        }
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        {
            let _ = preset;
            // Wayland without the RemoteDesktop portal (Sway, Hyprland): view only.
            if crate::portal::is_wayland() {
                match push::PushSource::open(&monitor, fps, false, wake) {
                    Ok(p) => return Ok(Source::Push(p)),
                    Err(e) => tracing::warn!(error = %e, "PipeWire screencast failed, falling back to polling"),
                }
                return Ok(Source::Poll { monitor });
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = wake;
        let _ = (layout, preset, fps);
        debug!("using polling capture");
        Ok(Source::Poll { monitor })
    }

    /// Poll sources capture now; push sources return the newest unseen frame.
    pub(crate) fn grab(&mut self) -> Result<Option<Grabbed>, MediaError> {
        match self {
            Source::Poll { monitor } => grab_monitor(monitor).map(Some),
            #[cfg(any(target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
            Source::Push(p) => p.take(),
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            Source::Portal(p) => p.take(),
        }
    }

    pub(crate) fn is_push(&self) -> bool {
        !matches!(self, Source::Poll { .. })
    }
}

#[cfg(any(target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
mod push {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::RecvTimeoutError;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use tracing::warn;

    use super::{Grabbed, Waker, now_ms, xerr};
    use crate::MediaError;
    use crate::encoder::CapturedFrame;

    type Slot = Arc<Mutex<Option<(xcap::Frame, u64)>>>;

    pub(crate) struct PushSource {
        recorder: xcap::VideoRecorder,
        slot: Slot,
        stop: Arc<AtomicBool>,
        alive: Arc<AtomicBool>,
    }

    impl PushSource {
        pub(crate) fn open(monitor: &xcap::Monitor, fps: u32, logical: bool, wake: Waker) -> Result<Self, MediaError> {
            #[cfg(target_os = "macos")]
            let (recorder, rx) = {
                let opts = xcap::VideoRecorderOptions::default()
                    .fps(fps)
                    .captures_cursor(true)
                    // Remote users must see the host's own windows (e.g. the
                    // "being controlled" banner), like any other app.
                    .excludes_own_windows(false)
                    .output_size(if logical { xcap::OutputSize::Logical } else { xcap::OutputSize::Native });
                monitor.video_recorder_with_options(opts).map_err(xerr)?
            };
            #[cfg(not(target_os = "macos"))]
            let (recorder, rx) = {
                let _ = (fps, logical);
                monitor.video_recorder().map_err(xerr)?
            };

            let slot: Slot = Arc::new(Mutex::new(None));
            let stop = Arc::new(AtomicBool::new(false));
            let alive = Arc::new(AtomicBool::new(true));
            {
                let (slot, stop, alive) = (slot.clone(), stop.clone(), alive.clone());
                std::thread::Builder::new().name("kr-capture-fwd".into()).spawn(move || {
                    // Drain the recorder continuously so the OS callback never
                    // blocks; keep only the newest frame.
                    while !stop.load(Ordering::Relaxed) {
                        match rx.recv_timeout(Duration::from_millis(250)) {
                            Ok(frame) => {
                                *slot.lock().unwrap_or_else(|e| e.into_inner()) = Some((frame, now_ms()));
                                wake();
                            }
                            Err(RecvTimeoutError::Timeout) => {}
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    }
                    alive.store(false, Ordering::Relaxed);
                    wake();
                })?;
            }
            if let Err(e) = recorder.start() {
                stop.store(true, Ordering::Relaxed);
                return Err(xerr(e));
            }
            Ok(Self { recorder, slot, stop, alive })
        }

        pub(crate) fn take(&mut self) -> Result<Option<Grabbed>, MediaError> {
            let latest = self.slot.lock().unwrap_or_else(|e| e.into_inner()).take();
            match latest {
                Some((f, captured_ms)) => {
                    if f.width == 0 || f.height == 0 || f.raw.len() < f.width as usize * f.height as usize * 4 {
                        warn!(width = f.width, height = f.height, "dropping malformed frame");
                        return Ok(None);
                    }
                    Ok(Some(Grabbed {
                        frame: CapturedFrame { width: f.width, height: f.height, rgba: f.raw },
                        captured_ms,
                        capture_time: Duration::ZERO,
                    }))
                }
                None if !self.alive.load(Ordering::Relaxed) => {
                    Err(MediaError::Capture("screen capture stream ended".into()))
                }
                None => Ok(None),
            }
        }
    }

    impl Drop for PushSource {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Err(e) = self.recorder.stop() {
                warn!(error = %e, "failed to stop capture stream");
            }
        }
    }
}

/// Whether Windows shows its secure desktop (UAC prompt, lock or sign-in screen):
/// capture fails until it closes. Always `false` elsewhere.
#[cfg(windows)]
pub(crate) fn screen_blocked() -> bool {
    use windows_sys::Win32::System::StationsAndDesktops::{
        CloseDesktop, DESKTOP_READOBJECTS, GetUserObjectInformationW, OpenInputDesktop, UOI_NAME,
    };
    // SAFETY: the handle is checked and closed; the buffer's size in bytes is passed.
    unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desktop.is_null() {
            return true; // only Windows itself may open the secure desktop
        }
        let mut name = [0u16; 64];
        let size = size_of_val(&name) as u32;
        let ok = GetUserObjectInformationW(desktop, UOI_NAME, name.as_mut_ptr().cast(), size, std::ptr::null_mut());
        CloseDesktop(desktop);
        let len = name.iter().position(|c| *c == 0).unwrap_or(name.len());
        ok != 0 && !String::from_utf16_lossy(&name[..len]).eq_ignore_ascii_case("Default")
    }
}

#[cfg(not(windows))]
pub(crate) fn screen_blocked() -> bool {
    false
}

/// Cursor position as a fraction of `bounds`, if cheaply available and on it.
pub(crate) fn cursor_fraction(bounds: &DesktopRect) -> Option<(f32, f32)> {
    let (x, y) = cursor::desktop_position()?;
    bounds.fraction_of(x, y)
}

#[cfg(target_os = "macos")]
mod cursor {
    use std::ffi::c_void;

    #[repr(C)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreate(source: *const c_void) -> *const c_void;
        fn CGEventGetLocation(event: *const c_void) -> CGPoint;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    /// Global cursor position in points (top-left of the main display = 0,0).
    pub(super) fn desktop_position() -> Option<(f64, f64)> {
        // SAFETY: CGEventCreate(NULL) returns a +1 event (or NULL) that we
        // release after reading its location.
        unsafe {
            let ev = CGEventCreate(std::ptr::null());
            if ev.is_null() {
                return None;
            }
            let p = CGEventGetLocation(ev);
            CFRelease(ev);
            Some((p.x, p.y))
        }
    }
}

#[cfg(windows)]
mod cursor {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetPhysicalCursorPos;

    /// Cursor position in physical virtual-desktop pixels (the space xcap reports).
    pub(super) fn desktop_position() -> Option<(f64, f64)> {
        let mut p = POINT { x: 0, y: 0 };
        // SAFETY: writes into a valid POINT.
        let ok = unsafe { GetPhysicalCursorPos(&mut p) };
        (ok != 0).then_some((p.x as f64, p.y as f64))
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod cursor {
    /// Not implemented on X11 yet (would need an extra round trip). On Wayland
    /// the portal's picture already has the cursor in it.
    pub(super) fn desktop_position() -> Option<(f64, f64)> {
        None
    }
}
