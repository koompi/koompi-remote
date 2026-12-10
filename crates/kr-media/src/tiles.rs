//! Tile-based change detection and dirty-rect merging (pure, platform independent).
//!
//! Frames are compared in fixed 64×64 tiles of the *captured* (source) image.
//! Dirty tiles are merged into a small number of rectangles so each rect can be
//! JPEG-encoded independently without paying the ~600 byte JPEG header too often.

/// Tile edge length in source pixels.
pub const TILE: u32 = 64;

/// Bitmap of changed tiles for one frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TileGrid {
    pub cols: u32,
    pub rows: u32,
    dirty: Vec<bool>,
}

impl TileGrid {
    /// Empty (all clean) grid covering a `width × height` image.
    pub fn new(width: u32, height: u32) -> Self {
        let cols = width.div_ceil(TILE);
        let rows = height.div_ceil(TILE);
        Self { cols, rows, dirty: vec![false; (cols * rows) as usize] }
    }

    /// Grid with every tile marked dirty.
    #[cfg(test)]
    pub fn all_dirty(width: u32, height: u32) -> Self {
        let mut g = Self::new(width, height);
        g.dirty.fill(true);
        g
    }

    #[inline]
    pub fn get(&self, col: u32, row: u32) -> bool {
        self.dirty[(row * self.cols + col) as usize]
    }

    #[inline]
    pub fn set(&mut self, col: u32, row: u32) {
        let i = (row * self.cols + col) as usize;
        self.dirty[i] = true;
    }

    /// Number of dirty tiles.
    pub fn count(&self) -> usize {
        self.dirty.iter().filter(|d| **d).count()
    }

    pub fn is_clean(&self) -> bool {
        !self.dirty.iter().any(|d| *d)
    }

    /// Halve the resolution (a coarse tile is dirty if any of its 2×2 children is).
    fn coarsen(&self) -> TileGrid {
        let cols = self.cols.div_ceil(2);
        let rows = self.rows.div_ceil(2);
        let mut out = TileGrid { cols, rows, dirty: vec![false; (cols * rows) as usize] };
        for r in 0..self.rows {
            for c in 0..self.cols {
                if self.get(c, r) {
                    out.set(c / 2, r / 2);
                }
            }
        }
        out
    }
}

/// Compare two tightly packed RGBA8 frames of identical size and return the dirty tiles.
///
/// Rows are compared tile-segment by tile-segment (256 bytes for a full tile);
/// a tile stops being compared as soon as one of its rows differs, and a whole
/// tile row is skipped once all of its tiles are known dirty.
///
/// Returns `None` if the buffers are too small for the given dimensions.
pub fn diff_tiles(prev: &[u8], cur: &[u8], width: u32, height: u32) -> Option<TileGrid> {
    let stride = width as usize * 4;
    let needed = stride.checked_mul(height as usize)?;
    if prev.len() < needed || cur.len() < needed || width == 0 || height == 0 {
        return None;
    }
    let mut grid = TileGrid::new(width, height);
    let tile_bytes = TILE as usize * 4;
    let cols = grid.cols as usize;
    let mut row_dirty = vec![false; cols];

    for tr in 0..grid.rows {
        row_dirty.fill(false);
        let mut remaining = cols;
        let y0 = (tr * TILE) as usize;
        let y1 = ((tr + 1) * TILE).min(height) as usize;
        for y in y0..y1 {
            let line_a = &prev[y * stride..(y + 1) * stride];
            let line_b = &cur[y * stride..(y + 1) * stride];
            if line_a == line_b {
                continue; // fast path: whole scanline identical
            }
            for (c, dirty) in row_dirty.iter_mut().enumerate() {
                if *dirty {
                    continue;
                }
                let s = c * tile_bytes;
                let e = (s + tile_bytes).min(stride);
                if line_a[s..e] != line_b[s..e] {
                    *dirty = true;
                    remaining -= 1;
                }
            }
            if remaining == 0 {
                break;
            }
        }
        for (c, dirty) in row_dirty.iter().enumerate() {
            if *dirty {
                grid.set(c as u32, tr);
            }
        }
    }
    Some(grid)
}

/// Rectangle in tile units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TileRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl TileRect {
    #[inline]
    pub fn area(&self) -> u64 {
        self.w as u64 * self.h as u64
    }
    #[inline]
    fn right(&self) -> u32 {
        self.x + self.w
    }
    #[inline]
    fn bottom(&self) -> u32 {
        self.y + self.h
    }
    fn union(&self, o: &TileRect) -> TileRect {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        TileRect { x, y, w: self.right().max(o.right()) - x, h: self.bottom().max(o.bottom()) - y }
    }
    fn contains(&self, o: &TileRect) -> bool {
        o.x >= self.x && o.y >= self.y && o.right() <= self.right() && o.bottom() <= self.bottom()
    }
    fn intersection_area(&self, o: &TileRect) -> u64 {
        let x0 = self.x.max(o.x);
        let y0 = self.y.max(o.y);
        let x1 = self.right().min(o.right());
        let y1 = self.bottom().min(o.bottom());
        if x1 > x0 && y1 > y0 { (x1 - x0) as u64 * (y1 - y0) as u64 } else { 0 }
    }
}

/// Above this many raw rects the grid is coarsened before the greedy pass
/// (bounds the O(n²) pair search).
const GREEDY_LIMIT: usize = 96;
/// Pairs whose bounding box wastes at most this many tiles are always merged:
/// one extra tile costs less than a second JPEG header.
const FREE_WASTE_TILES: u64 = 1;

/// Merge dirty tiles into at most `max_rects` rectangles that together cover
/// every dirty tile (they may also cover some clean tiles).
pub fn merge_tiles(grid: &TileGrid, max_rects: usize) -> Vec<TileRect> {
    let max_rects = max_rects.max(1);
    let mut rects = runs_to_rects(grid, 1);
    if rects.is_empty() {
        return rects;
    }
    // Coarsen until the greedy pass is cheap.
    let mut scale = 1u32;
    let mut coarse = grid.clone();
    while rects.len() > GREEDY_LIMIT {
        coarse = coarse.coarsen();
        scale *= 2;
        rects = runs_to_rects(&coarse, scale)
            .into_iter()
            .map(|r| clamp_rect(r, grid.cols, grid.rows))
            .collect();
    }
    greedy_merge(&mut rects, max_rects);
    rects
}

fn clamp_rect(r: TileRect, cols: u32, rows: u32) -> TileRect {
    let x = r.x.min(cols);
    let y = r.y.min(rows);
    TileRect { x, y, w: r.right().min(cols) - x, h: r.bottom().min(rows) - y }
}

/// Horizontal runs per tile row, then runs with identical x-span on consecutive
/// rows are stacked vertically. `scale` converts grid units to base tile units.
fn runs_to_rects(grid: &TileGrid, scale: u32) -> Vec<TileRect> {
    let mut done: Vec<TileRect> = Vec::new();
    // Rects still open from the previous row (they ended on row r-1).
    let mut open: Vec<TileRect> = Vec::new();
    for r in 0..grid.rows {
        let mut next_open: Vec<TileRect> = Vec::new();
        let mut c = 0;
        while c < grid.cols {
            if !grid.get(c, r) {
                c += 1;
                continue;
            }
            let start = c;
            while c < grid.cols && grid.get(c, r) {
                c += 1;
            }
            let (x, w) = (start, c - start);
            if let Some(pos) = open.iter().position(|o| o.x == x && o.w == w) {
                let mut o = open.swap_remove(pos);
                o.h += 1;
                next_open.push(o);
            } else {
                next_open.push(TileRect { x, y: r, w, h: 1 });
            }
        }
        done.append(&mut open);
        open = next_open;
    }
    done.append(&mut open);
    if scale != 1 {
        for d in &mut done {
            *d = TileRect { x: d.x * scale, y: d.y * scale, w: d.w * scale, h: d.h * scale };
        }
    }
    done.sort_by_key(|r| (r.y, r.x));
    done
}

/// Repeatedly merge the pair with the least wasted area until there are at most
/// `max_rects` rects and no pair can be merged for (almost) free.
fn greedy_merge(rects: &mut Vec<TileRect>, max_rects: usize) {
    loop {
        if rects.len() < 2 {
            return;
        }
        let mut best: Option<(usize, usize, u64)> = None;
        for i in 0..rects.len() {
            for j in (i + 1)..rects.len() {
                let u = rects[i].union(&rects[j]);
                let covered = rects[i].area() + rects[j].area() - rects[i].intersection_area(&rects[j]);
                let waste = u.area().saturating_sub(covered);
                if best.is_none_or(|(_, _, w)| waste < w) {
                    best = Some((i, j, waste));
                }
            }
        }
        let Some((i, j, waste)) = best else { return };
        if rects.len() <= max_rects && waste > FREE_WASTE_TILES {
            return;
        }
        let merged = rects[i].union(&rects[j]);
        // j > i: remove j first so index i stays valid.
        rects.swap_remove(j);
        rects.swap_remove(i);
        rects.retain(|r| !merged.contains(r));
        rects.push(merged);
    }
}

/// Rectangle in pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

impl PixelRect {
    #[inline]
    pub fn area(&self) -> u64 {
        self.w as u64 * self.h as u64
    }
}

/// Convert a tile rect to source pixels, clipped to the image.
pub fn tile_rect_to_pixels(r: &TileRect, width: u32, height: u32) -> PixelRect {
    let x = (r.x * TILE).min(width);
    let y = (r.y * TILE).min(height);
    let x1 = ((r.x + r.w) * TILE).min(width);
    let y1 = ((r.y + r.h) * TILE).min(height);
    PixelRect { x, y, w: x1 - x, h: y1 - y }
}

/// Map a source-space rect into the (downscaled) output surface, growing it by
/// `pad` output pixels on every side to cover the resampling filter support.
pub fn map_rect(r: &PixelRect, src: (u32, u32), dst: (u32, u32), pad: u32) -> PixelRect {
    if src == dst {
        return *r;
    }
    let sx = dst.0 as f64 / src.0 as f64;
    let sy = dst.1 as f64 / src.1 as f64;
    let x0 = ((r.x as f64 * sx).floor() as i64 - pad as i64).max(0) as u32;
    let y0 = ((r.y as f64 * sy).floor() as i64 - pad as i64).max(0) as u32;
    let x1 = (((r.x + r.w) as f64 * sx).ceil() as u32 + pad).min(dst.0);
    let y1 = (((r.y + r.h) as f64 * sy).ceil() as u32 + pad).min(dst.1);
    PixelRect { x: x0, y: y0, w: x1.saturating_sub(x0), h: y1.saturating_sub(y0) }
}

/// Split rects larger than `max_area` pixels into horizontal strips (heights a
/// multiple of 16 so 4:2:0 MCUs never straddle a seam) so they can be encoded —
/// and decoded by the viewer — in parallel.
pub fn split_large(rects: &[PixelRect], max_area: u64) -> Vec<PixelRect> {
    let mut out = Vec::with_capacity(rects.len());
    for r in rects {
        if r.area() <= max_area || r.h < 32 {
            out.push(*r);
            continue;
        }
        let pieces = r.area().div_ceil(max_area).max(1) as u32;
        let strip_h = (r.h.div_ceil(pieces)).div_ceil(16).max(1) * 16;
        let mut y = r.y;
        let end = r.y + r.h;
        while y < end {
            let h = strip_h.min(end - y);
            out.push(PixelRect { x: r.x, y, w: r.w, h });
            y += h;
        }
    }
    out
}

/// Cover a whole `width × height` surface with `n` horizontal strips.
pub fn full_frame_strips(width: u32, height: u32, n: u32) -> Vec<PixelRect> {
    let n = n.clamp(1, height.max(1));
    let strip_h = height.div_ceil(n).div_ceil(16).max(1) * 16;
    let mut out = Vec::new();
    let mut y = 0;
    while y < height {
        let h = strip_h.min(height - y);
        out.push(PixelRect { x: 0, y, w: width, h });
        y += h;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(w: u32, h: u32, v: u8) -> Vec<u8> {
        vec![v; (w * h * 4) as usize]
    }

    fn poke(buf: &mut [u8], w: u32, x: u32, y: u32) {
        let i = ((y * w + x) * 4) as usize;
        buf[i] ^= 0xFF;
    }

    #[test]
    fn identical_frames_are_clean() {
        let a = frame(200, 130, 7);
        let g = diff_tiles(&a, &a, 200, 130).unwrap();
        assert_eq!((g.cols, g.rows), (4, 3));
        assert!(g.is_clean());
    }

    #[test]
    fn single_pixel_marks_its_tile_including_edge_tiles() {
        let (w, h) = (200, 130); // partial tiles on the right/bottom edges
        let a = frame(w, h, 0);
        for &(x, y, col, row) in &[(0, 0, 0, 0), (199, 129, 3, 2), (64, 63, 1, 0), (130, 64, 2, 1)] {
            let mut b = a.clone();
            poke(&mut b, w, x, y);
            let g = diff_tiles(&a, &b, w, h).unwrap();
            assert_eq!(g.count(), 1, "pixel ({x},{y})");
            assert!(g.get(col, row), "pixel ({x},{y}) -> tile ({col},{row})");
        }
    }

    #[test]
    fn short_buffers_are_rejected() {
        let a = frame(10, 10, 0);
        assert!(diff_tiles(&a, &a[..10], 10, 10).is_none());
        assert!(diff_tiles(&a, &a, 0, 10).is_none());
    }

    fn covers_all(grid: &TileGrid, rects: &[TileRect]) -> bool {
        (0..grid.rows).all(|r| {
            (0..grid.cols).all(|c| {
                !grid.get(c, r) || rects.iter().any(|t| c >= t.x && c < t.x + t.w && r >= t.y && r < t.y + t.h)
            })
        })
    }

    #[test]
    fn merge_block_becomes_one_rect() {
        let mut g = TileGrid::new(64 * 10, 64 * 10);
        for r in 2..5 {
            for c in 3..7 {
                g.set(c, r);
            }
        }
        let rects = merge_tiles(&g, 16);
        assert_eq!(rects, vec![TileRect { x: 3, y: 2, w: 4, h: 3 }]);
    }

    #[test]
    fn merge_keeps_distant_regions_separate() {
        let mut g = TileGrid::new(64 * 20, 64 * 20);
        g.set(0, 0);
        g.set(19, 19);
        let rects = merge_tiles(&g, 16);
        assert_eq!(rects.len(), 2);
        assert!(covers_all(&g, &rects));
        assert_eq!(rects.iter().map(|r| r.area()).sum::<u64>(), 2);
    }

    #[test]
    fn merge_respects_max_rects_and_covers_everything() {
        // Checkerboard: worst case for run merging (n = 600 raw rects).
        let mut g = TileGrid::new(64 * 40, 64 * 30);
        for r in 0..30 {
            for c in 0..40 {
                if (r + c) % 2 == 0 {
                    g.set(c, r);
                }
            }
        }
        for max in [1, 4, 16, 32] {
            let rects = merge_tiles(&g, max);
            assert!(rects.len() <= max, "{} > {max}", rects.len());
            assert!(covers_all(&g, &rects));
            for r in &rects {
                assert!(r.x + r.w <= g.cols && r.y + r.h <= g.rows);
            }
        }
    }

    #[test]
    fn merge_l_shape() {
        let mut g = TileGrid::new(64 * 8, 64 * 8);
        for c in 0..5 {
            g.set(c, 0);
        }
        for r in 1..4 {
            g.set(0, r);
        }
        let rects = merge_tiles(&g, 16);
        assert!(covers_all(&g, &rects));
        assert!(rects.len() <= 2);
        // Never inflates to the full 5x4 bounding box when 2 rects are allowed.
        assert!(rects.iter().map(|r| r.area()).sum::<u64>() <= 9);
    }

    #[test]
    fn all_dirty_is_one_rect() {
        let g = TileGrid::all_dirty(1920, 1080);
        assert_eq!(merge_tiles(&g, 16), vec![TileRect { x: 0, y: 0, w: 30, h: 17 }]);
    }

    #[test]
    fn tile_to_pixels_clips_edges() {
        let r = TileRect { x: 29, y: 16, w: 1, h: 1 };
        assert_eq!(tile_rect_to_pixels(&r, 1900, 1050), PixelRect { x: 1856, y: 1024, w: 44, h: 26 });
    }

    #[test]
    fn map_rect_scales_and_pads_within_bounds() {
        let r = PixelRect { x: 64, y: 64, w: 64, h: 64 };
        assert_eq!(map_rect(&r, (1920, 1080), (1920, 1080), 2), r);
        let m = map_rect(&r, (3840, 2160), (1920, 1080), 2);
        assert_eq!(m, PixelRect { x: 30, y: 30, w: 36, h: 36 });
        let edge = PixelRect { x: 3800, y: 2100, w: 40, h: 60 };
        let m = map_rect(&edge, (3840, 2160), (1920, 1080), 2);
        assert_eq!(m.x + m.w, 1920);
        assert_eq!(m.y + m.h, 1080);
    }

    #[test]
    fn split_large_covers_exactly() {
        let r = PixelRect { x: 10, y: 5, w: 1000, h: 1000 };
        let parts = split_large(&[r], 200_000);
        assert!(parts.len() >= 5);
        assert_eq!(parts.iter().map(|p| p.area()).sum::<u64>(), r.area());
        assert!(parts.iter().all(|p| p.x == 10 && p.w == 1000));
        assert!(parts[..parts.len() - 1].iter().all(|p| p.h % 16 == 0));
        let small = PixelRect { x: 0, y: 0, w: 64, h: 64 };
        assert_eq!(split_large(&[small], 200_000), vec![small]);
    }

    #[test]
    fn strips_cover_frame() {
        for (w, h, n) in [(1920, 1080, 8), (1280, 720, 1), (100, 7, 8), (3024, 1964, 12)] {
            let s = full_frame_strips(w, h, n);
            assert!(s.len() as u32 <= n.max(1));
            assert_eq!(s.iter().map(|p| p.area()).sum::<u64>(), w as u64 * h as u64);
            assert_eq!(s.last().map(|p| p.y + p.h), Some(h));
        }
    }
}
