//! Display enumeration with a stable index ordering shared by capture and input.

use kr_proto::session::DisplayInfo;
use tracing::warn;

use crate::MediaError;

/// A display's rectangle in the global *desktop* coordinate space — the space
/// input injection works in:
/// - macOS: points (logical), origin = top-left of the main display;
/// - Windows: physical pixels of the virtual desktop;
/// - Linux/X11: root-window pixels;
/// - Linux/Wayland: the desktop's own units, before scaling to pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DesktopRect {
    /// Left edge.
    pub x: i32,
    /// Top edge.
    pub y: i32,
    /// Width in desktop units.
    pub width: u32,
    /// Height in desktop units.
    pub height: u32,
}

impl DesktopRect {
    /// Position of a desktop point as a fraction of this rect, `None` if outside.
    pub fn fraction_of(&self, px: f64, py: f64) -> Option<(f32, f32)> {
        if self.width == 0 || self.height == 0 || !px.is_finite() || !py.is_finite() {
            return None;
        }
        let fx = (px - self.x as f64) / self.width as f64;
        let fy = (py - self.y as f64) / self.height as f64;
        ((0.0..1.0).contains(&fx) && (0.0..1.0).contains(&fy)).then_some((fx as f32, fy as f32))
    }
}

/// Geometry of one display. `index` is the stable index used everywhere in the
/// protocol (`DisplayInfo::index`, `SelectDisplay`, input `display`).
#[derive(Debug, Clone, PartialEq)]
pub struct DisplayLayout {
    /// Protocol display index.
    pub index: u32,
    /// Platform display id (CGDirectDisplayID / HMONITOR / RandR output).
    pub id: u32,
    /// Bounds in desktop (injection) coordinates.
    pub bounds: DesktopRect,
    /// Physical pixel size (what the capturer produces at native resolution).
    pub pixel_width: u32,
    /// Physical pixel height.
    pub pixel_height: u32,
    /// Backing scale factor (2.0 on Retina).
    pub scale: f32,
    /// Main/primary display.
    pub primary: bool,
}

/// What the ordering is computed from (pure, unit-tested).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RawDisplay {
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f32,
    pub primary: bool,
}

/// Stable ordering: primary display first, then left-to-right, top-to-bottom,
/// then by platform id. Identical on every call for an unchanged configuration,
/// independent of the order the OS reports displays in.
pub(crate) fn order_displays(raws: &mut [RawDisplay]) {
    raws.sort_by_key(|r| (!r.primary, r.x, r.y, r.id));
}

pub(crate) fn sanitize_scale(scale: f32) -> f32 {
    if scale.is_finite() && scale > 0.0 && scale <= 8.0 { scale } else { 1.0 }
}

/// Physical pixels for a display reported in desktop units.
pub(crate) fn pixel_size(width: u32, height: u32, scale: f32) -> (u32, u32) {
    if cfg!(target_os = "macos") {
        // Desktop units are points on macOS.
        (((width as f32) * scale).round().max(1.0) as u32, ((height as f32) * scale).round().max(1.0) as u32)
    } else {
        (width, height)
    }
}

fn layout_from_raw(index: u32, r: &RawDisplay) -> DisplayLayout {
    let (pixel_width, pixel_height) = pixel_size(r.width, r.height, r.scale);
    DisplayLayout {
        index,
        id: r.id,
        bounds: DesktopRect { x: r.x, y: r.y, width: r.width, height: r.height },
        pixel_width,
        pixel_height,
        scale: r.scale,
        primary: r.primary,
    }
}

fn raw_of(m: &xcap::Monitor) -> Result<RawDisplay, xcap::XCapError> {
    Ok(RawDisplay {
        id: m.id()?,
        x: m.x()?,
        y: m.y()?,
        width: m.width()?,
        height: m.height()?,
        scale: sanitize_scale(m.scale_factor().unwrap_or(1.0)),
        primary: m.is_primary().unwrap_or(false),
    })
}

/// Enumerate displays in stable order together with their xcap handles.
pub(crate) fn enumerate() -> Result<Vec<(xcap::Monitor, DisplayLayout)>, MediaError> {
    let monitors = xcap::Monitor::all().map_err(|e| MediaError::Capture(e.to_string()))?;
    let mut items: Vec<(xcap::Monitor, RawDisplay)> = Vec::with_capacity(monitors.len());
    for m in monitors {
        match raw_of(&m) {
            Ok(raw) if raw.width > 0 && raw.height > 0 => items.push((m, raw)),
            Ok(_) => warn!("skipping display with zero size"),
            Err(e) => warn!(error = %e, "skipping display that could not be queried"),
        }
    }
    let mut raws: Vec<RawDisplay> = items.iter().map(|(_, r)| *r).collect();
    order_displays(&mut raws);
    let mut out = Vec::with_capacity(raws.len());
    for (index, raw) in raws.iter().enumerate() {
        if let Some(pos) = items.iter().position(|(_, r)| r == raw) {
            let (m, _) = items.swap_remove(pos);
            out.push((m, layout_from_raw(index as u32, raw)));
        }
    }
    Ok(out)
}

/// Display geometry in protocol index order, without names (cheap; used by
/// kr-input on every coordinate mapping refresh).
pub fn display_layout() -> Result<Vec<DisplayLayout>, MediaError> {
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    if crate::portal::supported() {
        return Ok(wayland_layouts());
    }
    Ok(enumerate()?.into_iter().map(|(_, l)| l).collect())
}

/// All displays, `index` = position in this list (stable ordering: primary
/// first, then left-to-right, top-to-bottom). Sizes are physical pixels.
///
/// On macOS, human-readable names come from `NSScreen`, which is only queried
/// when called on the main thread; elsewhere a generic name is used.
pub fn list_displays() -> Result<Vec<DisplayInfo>, MediaError> {
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    if crate::portal::supported() {
        return Ok(wayland_layouts().iter().map(generic_info).collect());
    }
    Ok(enumerate()?
        .into_iter()
        .map(|(m, l)| DisplayInfo {
            index: l.index,
            name: display_name(&m, &l),
            width: l.pixel_width,
            height: l.pixel_height,
            scale_milli: (l.scale * 1000.0).round() as u32,
            primary: l.primary,
        })
        .collect())
}

/// Wayland: the screens the user shares. Before they have chosen, one screen
/// whose size isn't known yet; the list is read again with the first picture.
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn wayland_layouts() -> Vec<DisplayLayout> {
    match crate::portal::current() {
        Some(session) => session.layouts(),
        None => {
            let raw = RawDisplay { id: 0, x: 0, y: 0, width: 1920, height: 1080, scale: 1.0, primary: true };
            vec![layout_from_raw(0, &raw)]
        }
    }
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn generic_info(l: &DisplayLayout) -> DisplayInfo {
    DisplayInfo {
        index: l.index,
        name: format!("Display {}", l.index + 1),
        width: l.pixel_width,
        height: l.pixel_height,
        scale_milli: 1000,
        primary: l.primary,
    }
}

fn display_name(m: &xcap::Monitor, l: &DisplayLayout) -> String {
    let fallback = || {
        if m.is_builtin().unwrap_or(false) {
            "Built-in Display".to_string()
        } else {
            format!("Display {}", l.index + 1)
        }
    };
    if !friendly_name_allowed() {
        return fallback();
    }
    match m.friendly_name() {
        Ok(n) if !n.trim().is_empty() && !n.starts_with("Unknown Monitor") => n,
        _ => fallback(),
    }
}

/// xcap reads friendly names through AppKit (`NSScreen`) on macOS, which must
/// not be touched off the main thread.
#[cfg(target_os = "macos")]
fn friendly_name_allowed() -> bool {
    unsafe extern "C" {
        fn pthread_main_np() -> std::ffi::c_int;
    }
    // SAFETY: plain libc query without arguments.
    unsafe { pthread_main_np() == 1 }
}

#[cfg(not(target_os = "macos"))]
fn friendly_name_allowed() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(id: u32, x: i32, y: i32, primary: bool) -> RawDisplay {
        RawDisplay { id, x, y, width: 1920, height: 1080, scale: 1.0, primary }
    }

    #[test]
    fn ordering_is_primary_then_left_to_right() {
        let mut a = vec![raw(7, 1920, 0, false), raw(3, -1920, 0, false), raw(9, 0, 0, true), raw(1, 1920, -1080, false)];
        order_displays(&mut a);
        assert_eq!(a.iter().map(|r| r.id).collect::<Vec<_>>(), vec![9, 3, 1, 7]);
        // Independent of input order.
        let mut b = vec![raw(1, 1920, -1080, false), raw(9, 0, 0, true), raw(7, 1920, 0, false), raw(3, -1920, 0, false)];
        order_displays(&mut b);
        assert_eq!(a, b);
    }

    #[test]
    fn scale_sanitized() {
        assert_eq!(sanitize_scale(2.0), 2.0);
        assert_eq!(sanitize_scale(0.0), 1.0);
        assert_eq!(sanitize_scale(f32::NAN), 1.0);
        assert_eq!(sanitize_scale(-1.0), 1.0);
    }

    #[test]
    fn pixel_size_per_platform() {
        let (w, h) = pixel_size(1512, 982, 2.0);
        if cfg!(target_os = "macos") {
            assert_eq!((w, h), (3024, 1964));
        } else {
            assert_eq!((w, h), (1512, 982));
        }
    }

    #[test]
    fn fraction_of_rect() {
        let r = DesktopRect { x: -1512, y: 0, width: 1512, height: 982 };
        assert_eq!(r.fraction_of(-1512.0, 0.0), Some((0.0, 0.0)));
        assert_eq!(r.fraction_of(-756.0, 491.0), Some((0.5, 0.5)));
        assert_eq!(r.fraction_of(0.0, 10.0), None);
        assert_eq!(r.fraction_of(f64::NAN, 10.0), None);
    }
}
