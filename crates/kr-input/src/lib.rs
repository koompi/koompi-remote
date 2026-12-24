//! # kr-input — input injection and clipboard sync
//!
//! Host-side input for KOOMPI Remote (ARCHITECTURE §4.4).
//!
//! * [`Injector`] — injects [`kr_proto::session::InputEvent`]s on a dedicated
//!   thread. Pointer coordinates are normalised (0..1) to the target display
//!   and mapped onto that display's **logical** desktop bounds from
//!   [`kr_media::display_layout`] (points on macOS — a Retina display captured at
//!   3024×1964 px is injected in 1512×982 pt; physical pixels on Windows/X11,
//!   the desktop's own units on Wayland), so
//!   display indices always match the capturer's ordering. Keys are W3C
//!   `KeyboardEvent.code` values mapped through [`keymap`]; every pressed key
//!   and button is tracked so [`Injector::release_all`] never leaves a stuck
//!   modifier on the host. The queue is bounded ([`Injector::try_inject`]
//!   reports [`InputError::QueueFull`]) and [`Injector::cancel_pending`] is a
//!   real kill switch: queued events are discarded, not drained.
//! * [`ClipboardSync`] — polls the local clipboard every 500 ms, emits changes
//!   (text; PNG images on macOS/Windows) on a tokio channel, and applies the
//!   peer's clipboard without echoing it back.
//!
//! ## Backends
//! | OS | pointer / keyboard | text | wheel |
//! |---|---|---|---|
//! | macOS | CGEvent via `enigo` (kVK codes, modifier flags, click counts, drag events, media keys) | CGEvent unicode | pixel scroll events |
//! | Windows | `SendInput` (absolute over the virtual desktop, set-1 scan codes + E0 flag) | `KEYEVENTF_UNICODE` | high-resolution `WHEEL`/`HWHEEL` (120 per 100 px) |
//! | Linux X11 | XTest via `enigo` (US keysyms) | XTest | buttons 4–7, one click per 100 px |
//! | Linux Wayland | RemoteDesktop portal ([`kr_media::portal`], evdev key codes) | portal keysyms | portal wheel clicks, one per 100 px |
//!
//! macOS needs the Accessibility permission (see
//! [`kr_media::request_accessibility`]); the injector opens its backend lazily
//! and retries every 2 s, so permission granted mid-session starts working
//! without a restart. Events arriving while it is unavailable are dropped.
//!
//! ## Example
//! ```no_run
//! use kr_input::{ClipboardSync, Injector};
//! use kr_proto::session::{ClipboardData, InputEvent};
//!
//! # async fn demo() -> Result<(), kr_input::InputError> {
//! let injector = Injector::spawn()?;
//! injector.inject(0, InputEvent::MouseMove { x: 0.5, y: 0.5 });
//! injector.release_all();
//!
//! let (clipboard, mut local_changes) = ClipboardSync::spawn();
//! clipboard.set_remote(ClipboardData::Text("from the viewer".into()));
//! while let Some(data) = local_changes.recv().await {
//!     // send SessionMsg::Clipboard(data) to the peer
//! #   let _ = data; break;
//! }
//! # Ok(()) }
//! ```

#![warn(missing_docs)]

mod clipboard;
pub mod coords;
mod error;
mod injector;
pub mod keymap;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
mod linux;

pub use clipboard::{ClipboardSync, MAX_PNG_BYTES, MAX_TEXT_BYTES, POLL_INTERVAL};
pub use error::InputError;
pub use injector::{Injector, MAX_QUEUED_EVENTS, MAX_QUEUED_TEXT_BYTES};
