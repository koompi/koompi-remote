//! Coordinate mapping and wheel accumulation (pure).

use kr_media::{DesktopRect, DisplayLayout};

/// Map normalised (0..1) display coordinates to a desktop point inside
/// `bounds` (points on macOS, physical pixels on Windows/X11). Values outside
/// 0..1 are clamped onto the display edge; non-finite values return `None`.
pub fn map_point(nx: f32, ny: f32, bounds: &DesktopRect) -> Option<(i32, i32)> {
    if !nx.is_finite() || !ny.is_finite() || bounds.width == 0 || bounds.height == 0 {
        return None;
    }
    let fx = nx.clamp(0.0, 1.0) as f64;
    let fy = ny.clamp(0.0, 1.0) as f64;
    // 1.0 maps onto the last pixel of this display, not the first of its neighbour.
    let dx = (fx * bounds.width as f64).floor().min(bounds.width as f64 - 1.0);
    let dy = (fy * bounds.height as f64).floor().min(bounds.height as f64 - 1.0);
    Some(((bounds.x as f64 + dx) as i32, (bounds.y as f64 + dy) as i32))
}

/// Bounding box of all displays (the Windows "virtual desktop").
pub fn virtual_desktop(layouts: &[DisplayLayout]) -> Option<DesktopRect> {
    let first = layouts.first()?;
    let (mut x0, mut y0) = (first.bounds.x as i64, first.bounds.y as i64);
    let (mut x1, mut y1) = (x0 + first.bounds.width as i64, y0 + first.bounds.height as i64);
    for l in &layouts[1..] {
        x0 = x0.min(l.bounds.x as i64);
        y0 = y0.min(l.bounds.y as i64);
        x1 = x1.max(l.bounds.x as i64 + l.bounds.width as i64);
        y1 = y1.max(l.bounds.y as i64 + l.bounds.height as i64);
    }
    Some(DesktopRect { x: x0 as i32, y: y0 as i32, width: (x1 - x0) as u32, height: (y1 - y0) as u32 })
}

/// Desktop pixel → `SendInput` absolute coordinates (0..=65535 across the
/// virtual desktop, used with `MOUSEEVENTF_VIRTUALDESK`).
pub fn to_windows_absolute(x: i32, y: i32, vd: &DesktopRect) -> (i32, i32) {
    let norm = |v: i32, origin: i32, len: u32| -> i32 {
        let span = (len.max(2) - 1) as f64;
        let rel = (v as f64 - origin as f64).clamp(0.0, span);
        (rel * 65535.0 / span).round() as i32
    };
    (norm(x, vd.x, vd.width), norm(y, vd.y, vd.height))
}

/// Converts browser pixel wheel deltas into whole platform wheel units,
/// carrying the fractional remainder (trackpads send many tiny deltas).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheelAccumulator {
    px_per_unit: f64,
    acc_x: f64,
    acc_y: f64,
}

/// Largest per-event delta accepted (px); guards against absurd values.
const MAX_WHEEL_PX: f64 = 10_000.0;

impl WheelAccumulator {
    /// `px_per_unit`: how many CSS pixels make one platform unit.
    pub fn new(px_per_unit: f64) -> Self {
        Self { px_per_unit: if px_per_unit > 0.0 { px_per_unit } else { 1.0 }, acc_x: 0.0, acc_y: 0.0 }
    }

    /// Add a delta (positive = right/down) and return the whole units to emit.
    pub fn push(&mut self, dx: f32, dy: f32) -> (i32, i32) {
        fn axis(acc: &mut f64, d: f32, unit: f64) -> i32 {
            if !d.is_finite() || d == 0.0 {
                return 0;
            }
            let d = (d as f64).clamp(-MAX_WHEEL_PX, MAX_WHEEL_PX);
            if acc.signum() != d.signum() {
                *acc = 0.0; // direction change: drop the stale remainder
            }
            *acc += d / unit;
            let whole = acc.trunc();
            *acc -= whole;
            whole as i32
        }
        (axis(&mut self.acc_x, dx, self.px_per_unit), axis(&mut self.acc_y, dy, self.px_per_unit))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: i32, y: i32, w: u32, h: u32) -> DesktopRect {
        DesktopRect { x, y, width: w, height: h }
    }

    #[test]
    fn maps_corners_and_center_in_points() {
        // Retina MacBook: 3024x1964 px captured, 1512x982 points injected.
        let b = rect(0, 0, 1512, 982);
        assert_eq!(map_point(0.0, 0.0, &b), Some((0, 0)));
        assert_eq!(map_point(0.5, 0.5, &b), Some((756, 491)));
        assert_eq!(map_point(1.0, 1.0, &b), Some((1511, 981)));
    }

    #[test]
    fn secondary_display_with_negative_origin() {
        let b = rect(-1920, -200, 1920, 1080);
        assert_eq!(map_point(0.0, 0.0, &b), Some((-1920, -200)));
        assert_eq!(map_point(1.0, 1.0, &b), Some((-1, 879)));
        assert_eq!(map_point(0.25, 0.5, &b), Some((-1440, 340)));
    }

    #[test]
    fn clamps_and_rejects_garbage() {
        let b = rect(100, 50, 800, 600);
        assert_eq!(map_point(-3.0, 7.0, &b), Some((100, 649)));
        assert_eq!(map_point(f32::NAN, 0.5, &b), None);
        assert_eq!(map_point(0.5, f32::INFINITY, &b), None);
        assert_eq!(map_point(0.5, 0.5, &rect(0, 0, 0, 10)), None);
    }

    fn layout(x: i32, y: i32, w: u32, h: u32) -> DisplayLayout {
        DisplayLayout {
            index: 0,
            id: 0,
            bounds: rect(x, y, w, h),
            pixel_width: w,
            pixel_height: h,
            scale: 1.0,
            primary: false,
        }
    }

    #[test]
    fn virtual_desktop_union() {
        assert_eq!(virtual_desktop(&[]), None);
        let vd = virtual_desktop(&[layout(0, 0, 2560, 1440), layout(-1920, 300, 1920, 1080)]).unwrap();
        assert_eq!(vd, rect(-1920, 0, 4480, 1440));
    }

    #[test]
    fn windows_absolute_covers_full_range() {
        let vd = rect(-1920, 0, 4480, 1440);
        assert_eq!(to_windows_absolute(-1920, 0, &vd), (0, 0));
        assert_eq!(to_windows_absolute(2559, 1439, &vd), (65535, 65535));
        let (x, _) = to_windows_absolute(0, 0, &vd);
        assert!((28000..28100).contains(&x), "{x}"); // 1920/4479 of the range
        assert_eq!(to_windows_absolute(-5000, 99999, &vd), (0, 65535));
    }

    #[test]
    fn wheel_accumulates_fractions_and_resets_on_reversal() {
        let mut w = WheelAccumulator::new(100.0);
        assert_eq!(w.push(0.0, 40.0), (0, 0));
        assert_eq!(w.push(0.0, 40.0), (0, 0));
        assert_eq!(w.push(0.0, 40.0), (0, 1)); // 120 px -> 1 step, 20 carried
        assert_eq!(w.push(0.0, -30.0), (0, 0)); // reversal drops the +20
        assert_eq!(w.push(0.0, -80.0), (0, -1));
        assert_eq!(w.push(250.0, 0.0), (2, 0));
        assert_eq!(w.push(f32::NAN, f32::INFINITY), (0, 0));
        let mut px = WheelAccumulator::new(1.0);
        assert_eq!(px.push(0.4, 2.6), (0, 2));
        assert_eq!(px.push(0.7, 0.5), (1, 1));
        let mut big = WheelAccumulator::new(1.0);
        assert_eq!(big.push(0.0, 1e9), (0, 10_000));
    }
}
