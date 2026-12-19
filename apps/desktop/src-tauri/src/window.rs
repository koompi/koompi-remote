//! The main window opens where it was closed, as OneLab Control's console does (its
//! `src-tauri/src/window.rs`): same place and size, or maximised.
//!
//! * The saved window still fits a screen: it opens exactly there. Windows' invisible
//!   resize borders may stick out of the screen a little ([`SLACK`]), as they do on a window
//!   snapped to an edge.
//! * It sticks out of the screen it was on (a smaller screen, other Windows scaling): it
//!   opens on that screen, shrunk to fit and centred ([`crate::fit_window_to_screen`]).
//! * That screen is gone (a monitor unplugged), or nothing is saved yet: it opens as on the
//!   first launch, 1180×760 points centred, fitted to the screen.
//!
//! Full screen (a session shown full screen) is not saved, nor is a maximised or minimised
//! window's place: the window reopens at its last normal place, maximised if it was.
//!
//! The window starts hidden (`"visible": false` in tauri.conf.json) and [`place`] shows it:
//! Tauri shows the windows of tauri.conf.json before `setup` runs, so a shown window would
//! appear at the default place and then jump.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, PhysicalPosition, PhysicalSize, WebviewWindow, WindowEvent};

use crate::{Rect, fit_window_to_screen};

/// In the data dir, next to `settings.json`: one per `KR_PROFILE`.
const FILE: &str = "window.json";

/// Room for Windows' invisible resize borders, which count in the window's outer size.
const SLACK: u32 = 24;

/// Where the window was, in physical pixels: its outer top-left corner and its inner size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
struct Placement {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
    maximized: bool,
}

/// How a saved window opens on the screens there are now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Restore {
    AsSaved,
    Fitted,
    Default,
}

/// The place to save: kept as the window moves and resizes, written when the window closes
/// and when the app quits (⌘Q on macOS quits without closing the window first). Not on every
/// move: dragging the window would write the file many times a second.
struct Memory {
    path: PathBuf,
    last: Mutex<Option<Placement>>,
}

/// Restore the main window, show it, and remember where it is. Never fails: at worst the
/// window shows at the default size, fitted to the screen.
pub fn place(window: &WebviewWindow, data_dir: &Path) {
    let path = data_dir.join(FILE);
    let saved = std::fs::read(&path).ok().and_then(|bytes| serde_json::from_slice::<Placement>(&bytes).ok());
    let areas: Vec<Rect> = window
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(|m| {
            let area = m.work_area();
            Rect { x: area.position.x, y: area.position.y, width: area.size.width, height: area.size.height }
        })
        .collect();
    let restored = match saved.map(|p| (p, how_to_restore(&p, frame(window), &areas))) {
        Some((p, how @ (Restore::AsSaved | Restore::Fitted))) => {
            // Position first: on Windows, a move to a screen with other scaling resizes the
            // window, and the size set afterwards wins.
            let _ = window.set_position(PhysicalPosition::new(p.x, p.y));
            let _ = window.set_size(PhysicalSize::new(p.width, p.height));
            // The normal place, taken before maximising: kept if the window closes maximised.
            let normal = match how {
                Restore::Fitted => {
                    fit_window_to_screen(window);
                    current(window).unwrap_or(p)
                }
                _ => p,
            };
            if p.maximized {
                let _ = window.maximize();
            }
            log::info!("window restored {how:?} at {p:?}");
            Some(Placement { maximized: p.maximized, ..normal })
        }
        _ => {
            fit_window_to_screen(window);
            None
        }
    };
    let _ = window.show();
    remember(window, path, restored);
}

/// Write the window's last place now. Called when the app quits.
pub fn save(app: &AppHandle) {
    if let Some(memory) = app.try_state::<Arc<Memory>>() {
        memory.write();
    }
}

impl Memory {
    fn write(&self) {
        let Some(placement) = self.last.lock().ok().and_then(|last| *last) else { return };
        match serde_json::to_vec(&placement) {
            Ok(json) => {
                if let Err(e) = std::fs::write(&self.path, json) {
                    log::warn!("cannot save the window place in {}: {e}", self.path.display());
                }
            }
            Err(e) => log::warn!("cannot save the window place: {e}"),
        }
    }

    /// Keep the window's place if it is a normal one (not full screen, not minimised), and
    /// whether it is maximised. A maximised window keeps the normal place it had before.
    fn track(&self, window: &WebviewWindow) {
        if window.is_fullscreen().unwrap_or(true) || window.is_minimized().unwrap_or(true) {
            return;
        }
        let maximized = window.is_maximized().unwrap_or(false);
        let Ok(mut last) = self.last.lock() else { return };
        if maximized {
            if let Some(p) = last.as_mut() {
                p.maximized = true;
            }
        } else if let Some(p) = current(window) {
            *last = Some(p);
        }
    }
}

/// Where the window is now, as a normal (not maximised) place.
fn current(window: &WebviewWindow) -> Option<Placement> {
    let (pos, size) = (window.outer_position().ok()?, window.inner_size().ok()?);
    Some(Placement { x: pos.x, y: pos.y, width: size.width, height: size.height, maximized: false })
}

fn remember(window: &WebviewWindow, path: PathBuf, restored: Option<Placement>) {
    let memory = Arc::new(Memory { path, last: Mutex::new(restored) });
    if restored.is_none() {
        memory.track(window);
    }
    window.app_handle().manage(memory.clone());
    let win = window.clone();
    window.on_window_event(move |event| match event {
        WindowEvent::Moved(_) | WindowEvent::Resized(_) => memory.track(&win),
        WindowEvent::CloseRequested { .. } => memory.write(),
        _ => {}
    });
}

/// The frame around the inner size (title bar, borders), as the window has it now.
fn frame(window: &WebviewWindow) -> (u32, u32) {
    match (window.outer_size(), window.inner_size()) {
        (Ok(outer), Ok(inner)) => (outer.width.saturating_sub(inner.width), outer.height.saturating_sub(inner.height)),
        _ => (0, 0),
    }
}

/// `AsSaved` when the saved window (`frame` = outer − inner size) lies inside the work area
/// of a screen that is still there, give or take [`SLACK`]; `Fitted` when the middle of its
/// title bar is on such a screen but the window sticks out of it; else `Default`.
fn how_to_restore(p: &Placement, frame: (u32, u32), areas: &[Rect]) -> Restore {
    let (x, y) = (i64::from(p.x), i64::from(p.y));
    let (w, h) = (i64::from(p.width) + i64::from(frame.0), i64::from(p.height) + i64::from(frame.1));
    let (title_x, title_y) = (x + w / 2, y + 8);
    let slack = i64::from(SLACK);
    let Some(area) = areas.iter().find(|a| {
        let (ax, ay) = (i64::from(a.x), i64::from(a.y));
        title_x >= ax && title_x < ax + i64::from(a.width) && title_y >= ay && title_y < ay + i64::from(a.height)
    }) else {
        return Restore::Default;
    };
    let (ax, ay) = (i64::from(area.x), i64::from(area.y));
    let inside = x >= ax - slack
        && y >= ay - slack
        && x + w <= ax + i64::from(area.width) + slack
        && y + h <= ay + i64::from(area.height) + slack;
    if inside { Restore::AsSaved } else { Restore::Fitted }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, width: u32, height: u32) -> Rect {
        Rect { x, y, width, height }
    }

    fn at(x: i32, y: i32, width: u32, height: u32) -> Placement {
        Placement { x, y, width, height, maximized: false }
    }

    /// 1920×1080 at 100% above a 48 px taskbar, and a 1366×768 screen to its left.
    const SCREENS: [Rect; 2] =
        [Rect { x: 0, y: 0, width: 1920, height: 1032 }, Rect { x: -1366, y: 0, width: 1366, height: 728 }];
    const FRAME: (u32, u32) = (16, 39);

    #[test]
    fn a_window_that_still_fits_opens_where_it_was() {
        assert_eq!(how_to_restore(&at(370, 145, 1180, 760), FRAME, &SCREENS), Restore::AsSaved);
        assert_eq!(how_to_restore(&at(-1300, 10, 1180, 600), FRAME, &SCREENS), Restore::AsSaved);
    }

    #[test]
    fn a_window_snapped_to_an_edge_keeps_its_place() {
        // Windows puts the invisible resize border 7 px past the screen's edge.
        assert_eq!(how_to_restore(&at(-7, 0, 944, 986), FRAME, &[SCREENS[0]]), Restore::AsSaved);
    }

    #[test]
    fn a_window_bigger_than_its_screen_now_is_fitted() {
        // Saved on a 1920×1080 screen, which is now 1366×768.
        let small = [rect(0, 0, 1366, 728)];
        assert_eq!(how_to_restore(&at(370, 145, 1180, 760), FRAME, &small), Restore::Fitted);
    }

    #[test]
    fn a_window_on_an_unplugged_monitor_opens_as_on_the_first_launch() {
        assert_eq!(how_to_restore(&at(-1300, 10, 1180, 600), FRAME, &[SCREENS[0]]), Restore::Default);
        assert_eq!(how_to_restore(&at(370, 145, 1180, 760), FRAME, &[]), Restore::Default);
    }

    #[test]
    fn the_saved_file_reads_back() {
        let p = Placement { x: -1300, y: 10, width: 1180, height: 600, maximized: true };
        let json = serde_json::to_vec(&p).unwrap();
        assert_eq!(serde_json::from_slice::<Placement>(&json).unwrap(), p);
    }
}
