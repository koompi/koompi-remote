//! # kr-media — screen capture, change detection and JPEG encoding
//!
//! KOOMPI Remote's host-side video pipeline (ARCHITECTURE §4.3):
//!
//! ```text
//!  OS capture ──▶ 64×64 tile diff ──▶ merge dirty tiles ──▶ downscale ──▶ JPEG per rect
//!  (capture thread)   vs. last *returned* frame   (≤16 rects)     (preset)     (parallel)
//! ```
//!
//! * [`list_displays`] / [`display_layout`] — displays in a **stable index
//!   order** (primary first, then left→right, top→bottom). kr-input maps input
//!   with [`display_layout`], so both crates always agree on what index `n` is.
//! * [`start_stream`] → [`VideoStream`] — pull model: [`VideoStream::next_frame`]
//!   waits for the frame interval *and* a change, and the returned rects cover
//!   everything changed since the previously returned frame. Rect coordinates
//!   and `width/height` are in the downscaled output space.
//! * [`os_permissions`], [`request_screen_recording`], [`request_accessibility`],
//!   [`open_permission_settings`] — macOS TCC handling (other OSes report
//!   [`PermissionState::NotApplicable`]).
//! * [`FrameEncoder`] — the capture-independent encoder, usable with synthetic
//!   frames; [`capture_once`] grabs a single full-resolution frame.
//!
//! ## Capture backends
//! | OS | backend | notes |
//! |---|---|---|
//! | macOS | ScreenCaptureKit stream (via `xcap`), CGWindowList polling fallback | frames only arrive on change; Retina frames are downscaled to points by the compositor when the preset allows it; cursor is drawn into the frame |
//! | Windows | GDI polling (`xcap`) | one capture per tick while a frame is wanted |
//! | Linux X11 | `GetImage` polling (`xcap`) | |
//! | Linux Wayland | PipeWire screencast portal (`xcap`), polling fallback | untested, see crate docs in the report |
//!
//! ## Quality presets
//! | preset | max width | JPEG q | fps | chroma |
//! |---|---|---|---|---|
//! | `Speed` | 1280 | 50 | 30 | 4:2:0 |
//! | `Balanced` | 1920 | 70 | 30 | 4:2:0 |
//! | `Best` | native | 85 | 20 | 4:4:4 |
//!
//! ## Example
//! ```no_run
//! # async fn demo() -> Result<(), kr_media::MediaError> {
//! use kr_media::{start_stream, StreamConfig};
//! use kr_proto::session::Quality;
//!
//! let mut stream = start_stream(StreamConfig { display: 0, quality: Quality::Balanced, max_fps: 0 })?;
//! loop {
//!     let frame = stream.next_frame().await?; // keyframe first, then deltas
//!     // send SessionMsg::VideoFrame(frame) ...
//! #   break;
//! }
//! # Ok(()) }
//! ```

#![warn(missing_docs)]

mod capture;
mod display;
mod encode;
mod encoder;
mod error;
mod permissions;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
mod pipewire_stream;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub mod portal;
mod quality;
mod scale;
mod stream;
mod tiles;

pub use capture::capture_once;
pub use display::{DesktopRect, DisplayLayout, display_layout, list_displays};
pub use encoder::{CapturedFrame, FrameEncoder, FrameMeta, FrameStats};
pub use error::MediaError;
pub use permissions::{
    OsPermissions, PermissionKind, PermissionState, open_permission_settings, os_permissions,
    permission_settings_url, request_accessibility, request_screen_recording,
};
pub use quality::QualityPreset;
pub use stream::{StreamConfig, VideoStream, start_stream};
/// Edge length of the change-detection tiles, in captured pixels.
pub use tiles::TILE as TILE_SIZE;
