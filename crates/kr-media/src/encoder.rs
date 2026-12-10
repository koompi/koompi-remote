//! Capture-independent frame encoder: diff → downscale → JPEG rects.
//!
//! [`FrameEncoder`] is what the capture thread of a [`crate::VideoStream`] runs
//! for every captured frame. It is public so it can be benchmarked and used with
//! synthetic frames (tests, `examples/synthetic_bench.rs`, headless tools).

use std::time::{Duration, Instant};

use kr_proto::session::{Quality, VideoCodec, VideoFrame};

use crate::MediaError;
use crate::encode::{JpegParams, default_threads, encode_rects};
use crate::quality::QualityPreset;
use crate::scale::{FILTER_PAD, Scaler, resize_parallel};
use crate::tiles::{
    PixelRect, diff_tiles, full_frame_strips, map_rect, merge_tiles, split_large, tile_rect_to_pixels,
};

/// If the merged dirty rects cover at least this share of the frame (percent),
/// a keyframe is sent instead.
const KEYFRAME_COVERAGE_PCT: u64 = 60;
/// Upper bound on rects per delta frame (each rect costs a ~600 byte JPEG header).
const MAX_RECTS: usize = 16;
/// Rects larger than this (output pixels) are split into strips for parallel encode.
const SPLIT_AREA: u64 = 160 * 1024;
/// JPEG baseline limit and a sanity bound on captured frames.
const MAX_DIM: u32 = 16_384;

/// One captured frame: tightly packed RGBA8, `width * height * 4` bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedFrame {
    /// Width in pixels.
    pub width: u32,
    /// Height in pixels.
    pub height: u32,
    /// RGBA8 pixels, rows top to bottom, no padding.
    pub rgba: Vec<u8>,
}

/// Per-frame metadata supplied by the capturer.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FrameMeta {
    /// Display index (as in [`crate::list_displays`]).
    pub display: u32,
    /// Capture time, ms since the UNIX epoch.
    pub captured_ms: u64,
    /// Cursor position as a fraction of the display (0..1 each axis), if known
    /// and on this display.
    pub cursor: Option<(f32, f32)>,
    /// The capture source already draws the cursor into the pixels.
    pub cursor_in_frame: bool,
}

/// Timings and sizes of the most recent frame (for stats overlays and benches).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameStats {
    /// Time spent grabbing the frame from the OS (0 for push-based capture,
    /// where conversion happens on the OS callback thread).
    pub capture: Duration,
    /// Tile comparison against the previously sent frame.
    pub diff: Duration,
    /// Downscale to the output surface (0 when no scaling is needed).
    pub resize: Duration,
    /// JPEG encode of all rects (wall clock, parallel).
    pub encode: Duration,
    /// Dirty 64×64 tiles found by the diff (0 for keyframes).
    pub dirty_tiles: usize,
    /// Rects in the frame.
    pub rects: usize,
    /// Total JPEG bytes in the frame.
    pub bytes: usize,
    /// Whether the frame was a keyframe.
    pub keyframe: bool,
    /// Output surface width.
    pub width: u32,
    /// Output surface height.
    pub height: u32,
}

/// Stateful encoder that turns full captured frames into delta [`VideoFrame`]s.
///
/// It remembers the last frame it *returned*; every new frame is diffed against
/// that, so if frames are skipped (backpressure) the next delta still covers
/// everything that changed in between.
pub struct FrameEncoder {
    preset: QualityPreset,
    quality: Quality,
    src: (u32, u32),
    out: (u32, u32),
    /// Last frame that was successfully returned, at capture resolution.
    reference: Option<Vec<u8>>,
    /// Downscaled surface (only used when `out != src`).
    surface: Vec<u8>,
    /// `surface` equals the downscale of `reference` (so deltas may resize regionally).
    surface_valid: bool,
    scaler: Scaler,
    force_key: bool,
    seq: u64,
    last_cursor: Option<(u32, u32)>,
    threads: usize,
    stats: FrameStats,
}

impl FrameEncoder {
    /// New encoder; the first frame will be a keyframe.
    pub fn new(quality: Quality) -> Self {
        Self {
            preset: QualityPreset::for_quality(quality),
            quality,
            src: (0, 0),
            out: (0, 0),
            reference: None,
            surface: Vec::new(),
            surface_valid: false,
            scaler: Scaler::new(),
            force_key: true,
            seq: 0,
            last_cursor: None,
            threads: default_threads(),
            stats: FrameStats::default(),
        }
    }

    /// Current quality level.
    pub fn quality(&self) -> Quality {
        self.quality
    }

    /// Current preset parameters.
    pub fn preset(&self) -> QualityPreset {
        self.preset
    }

    /// Change quality; the next frame is a keyframe at the new size.
    pub fn set_quality(&mut self, q: Quality) {
        if q != self.quality {
            self.quality = q;
            self.preset = QualityPreset::for_quality(q);
            if self.src != (0, 0) {
                self.out = self.preset.output_size(self.src.0, self.src.1);
            }
            self.force_key = true;
        }
    }

    /// The next frame will be a keyframe.
    pub fn request_keyframe(&mut self) {
        self.force_key = true;
    }

    /// Whether the next returned frame will be a keyframe.
    pub fn keyframe_pending(&self) -> bool {
        self.force_key || self.reference.is_none()
    }

    /// Whether a previous frame is held (needed by [`Self::reencode_keyframe`]).
    pub fn has_reference(&self) -> bool {
        self.reference.is_some()
    }

    /// Limit the number of JPEG worker threads (default: cores, max 8).
    pub fn set_threads(&mut self, n: usize) {
        self.threads = n.clamp(1, 64);
    }

    /// Forget the previous frame (e.g. after switching displays).
    pub fn reset(&mut self) {
        self.reference = None;
        self.surface_valid = false;
        self.force_key = true;
        self.last_cursor = None;
    }

    /// Output surface size for the current source, if a frame has been seen.
    pub fn output_size(&self) -> Option<(u32, u32)> {
        (self.out != (0, 0)).then_some(self.out)
    }

    /// Stats of the last call to [`Self::encode`] / [`Self::reencode_keyframe`]
    /// that produced a frame.
    pub fn last_stats(&self) -> &FrameStats {
        &self.stats
    }

    /// Encode `frame`. Returns `Ok(None)` when nothing changed since the last
    /// returned frame (and no keyframe is pending), otherwise a frame whose rects
    /// cover every change. On error the encoder state is unchanged, so the
    /// changes are reported again with the next frame.
    pub fn encode(&mut self, frame: CapturedFrame, meta: FrameMeta) -> Result<Option<VideoFrame>, MediaError> {
        let CapturedFrame { width, height, rgba } = frame;
        validate(width, height, &rgba)?;
        if (width, height) != self.src {
            self.src = (width, height);
            self.out = self.preset.output_size(width, height);
            self.reference = None;
            self.force_key = true;
        }
        let reference = self.reference.take();
        let result = self.encode_inner(&rgba, reference.as_deref(), meta);
        match result {
            Ok(Some(vf)) => {
                self.reference = Some(rgba);
                Ok(Some(vf))
            }
            other => {
                self.reference = reference;
                other
            }
        }
    }

    /// Re-send the last returned frame as a keyframe (for capturers that only
    /// deliver frames on change, when a keyframe is requested on a static
    /// screen). Returns `Ok(None)` if no frame has been seen yet.
    pub fn reencode_keyframe(&mut self, meta: FrameMeta) -> Result<Option<VideoFrame>, MediaError> {
        let Some(reference) = self.reference.take() else { return Ok(None) };
        self.force_key = true;
        let result = self.encode_inner(&reference, None, meta);
        self.reference = Some(reference);
        result
    }

    fn encode_inner(
        &mut self,
        rgba: &[u8],
        reference: Option<&[u8]>,
        meta: FrameMeta,
    ) -> Result<Option<VideoFrame>, MediaError> {
        let (w, h) = self.src;
        let (ow, oh) = self.out;
        let mut stats = FrameStats { width: ow, height: oh, ..FrameStats::default() };
        let mut keyframe = self.force_key || reference.is_none();
        let mut src_rects: Vec<PixelRect> = Vec::new();

        if let (false, Some(prev)) = (keyframe, reference) {
            let t = Instant::now();
            let grid = diff_tiles(prev, rgba, w, h)
                .ok_or_else(|| MediaError::InvalidFrame("frame buffer too small".into()))?;
            stats.dirty_tiles = grid.count();
            if !grid.is_clean() {
                src_rects = merge_tiles(&grid, MAX_RECTS).iter().map(|r| tile_rect_to_pixels(r, w, h)).collect();
                let area: u64 = src_rects.iter().map(PixelRect::area).sum();
                if area * 100 >= w as u64 * h as u64 * KEYFRAME_COVERAGE_PCT {
                    keyframe = true;
                    src_rects.clear();
                }
            }
            stats.diff = t.elapsed();
        }

        let cursor = meta.cursor.and_then(|c| cursor_to_pixels(c, (ow, oh)));
        if !keyframe && src_rects.is_empty() && cursor == self.last_cursor {
            return Ok(None);
        }

        let scaled = (ow, oh) != (w, h);
        let mapped: Vec<PixelRect> = if keyframe {
            Vec::new()
        } else {
            let pad = if scaled { FILTER_PAD } else { 0 };
            src_rects
                .iter()
                .map(|r| map_rect(r, (w, h), (ow, oh), pad))
                .filter(|r| r.w > 0 && r.h > 0)
                .collect()
        };

        let mut resized = false;
        if scaled && (keyframe || !mapped.is_empty()) {
            let t = Instant::now();
            let len = ow as usize * oh as usize * 4;
            let regional = !keyframe && self.surface_valid && self.surface.len() == len;
            // Until this frame is committed the surface no longer matches the reference.
            self.surface_valid = false;
            if regional {
                for r in &mapped {
                    self.scaler.resize_region(rgba, (w, h), &mut self.surface, (ow, oh), *r)?;
                }
            } else {
                self.surface.resize(len, 0);
                resize_parallel(rgba, (w, h), &mut self.surface, (ow, oh), self.threads, &mut self.scaler)?;
            }
            stats.resize = t.elapsed();
            resized = true;
        }

        let out_rects =
            if keyframe { full_frame_strips(ow, oh, self.threads as u32) } else { split_large(&mapped, SPLIT_AREA) };

        let t = Instant::now();
        let surface: &[u8] = if scaled { &self.surface } else { rgba };
        let params = JpegParams { quality: self.preset.jpeg_quality, chroma_444: self.preset.chroma_444 };
        let rects = encode_rects(surface, ow, &out_rects, params, self.threads)?;
        stats.encode = t.elapsed();
        if resized {
            // surface == resize(this frame) everywhere: later deltas can resize regionally.
            self.surface_valid = true;
        }

        stats.rects = rects.len();
        stats.bytes = rects.iter().map(|r| r.data.len()).sum();
        stats.keyframe = keyframe;
        self.stats = stats;
        self.force_key = false;
        self.last_cursor = cursor;
        let seq = self.seq;
        self.seq += 1;
        Ok(Some(VideoFrame {
            seq,
            display: meta.display,
            width: ow,
            height: oh,
            codec: VideoCodec::Jpeg,
            keyframe,
            captured_ms: meta.captured_ms,
            rects,
            cursor,
            cursor_in_frame: meta.cursor_in_frame,
        }))
    }
}

fn validate(width: u32, height: u32, rgba: &[u8]) -> Result<(), MediaError> {
    if width == 0 || height == 0 || width > MAX_DIM || height > MAX_DIM {
        return Err(MediaError::InvalidFrame(format!("unsupported size {width}x{height}")));
    }
    let needed = width as usize * height as usize * 4;
    if rgba.len() < needed {
        return Err(MediaError::InvalidFrame(format!("buffer has {} bytes, need {needed}", rgba.len())));
    }
    Ok(())
}

/// Fractional cursor position → output pixel, `None` when off this display.
pub(crate) fn cursor_to_pixels((fx, fy): (f32, f32), (ow, oh): (u32, u32)) -> Option<(u32, u32)> {
    if !(fx.is_finite() && fy.is_finite()) || !(0.0..1.0).contains(&fx) || !(0.0..1.0).contains(&fy) {
        return None;
    }
    let x = ((fx as f64 * ow as f64) as u32).min(ow.saturating_sub(1));
    let y = ((fy as f64 * oh as f64) as u32).min(oh.saturating_sub(1));
    Some((x, y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kr_proto::session::Quality;

    /// Desktop-ish synthetic frame: gradient background with a few solid boxes.
    fn synthetic(w: u32, h: u32, seed: u8) -> Vec<u8> {
        let mut v = vec![0u8; (w * h * 4) as usize];
        for y in 0..h {
            for x in 0..w {
                let i = ((y * w + x) * 4) as usize;
                v[i] = (x / 8) as u8 ^ seed;
                v[i + 1] = (y / 8) as u8;
                v[i + 2] = ((x + y) / 16) as u8;
                v[i + 3] = 255;
            }
        }
        v
    }

    fn fill_rect(buf: &mut [u8], w: u32, x0: u32, y0: u32, rw: u32, rh: u32, rgb: [u8; 3]) {
        for y in y0..y0 + rh {
            for x in x0..x0 + rw {
                let i = ((y * w + x) * 4) as usize;
                buf[i..i + 3].copy_from_slice(&rgb);
            }
        }
    }

    fn meta() -> FrameMeta {
        FrameMeta { display: 0, captured_ms: 1, cursor: None, cursor_in_frame: false }
    }

    fn decode(jpeg: &[u8]) -> image::RgbImage {
        image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).unwrap().to_rgb8()
    }

    /// Paint all rects of `vf` onto `canvas` (what the viewer does).
    fn apply(canvas: &mut image::RgbImage, vf: &VideoFrame) {
        if vf.keyframe {
            *canvas = image::RgbImage::new(vf.width, vf.height);
        }
        for r in &vf.rects {
            let img = decode(&r.data);
            assert_eq!(img.dimensions(), (r.w, r.h));
            image::imageops::replace(canvas, &img, r.x as i64, r.y as i64);
        }
    }

    /// Worst mean absolute error over 16×16 blocks. JPEG ringing gives large
    /// per-pixel errors at hard edges but a small block mean; a stale region
    /// (missed update) gives a large block mean.
    fn worst_block_mae(canvas: &image::RgbImage, rgba: &[u8]) -> f64 {
        let (w, h) = canvas.dimensions();
        let mut worst = 0f64;
        for by in (0..h).step_by(16) {
            for bx in (0..w).step_by(16) {
                let (mut sum, mut n) = (0u64, 0u64);
                for y in by..(by + 16).min(h) {
                    for x in bx..(bx + 16).min(w) {
                        let p = canvas.get_pixel(x, y);
                        let i = ((y * w + x) * 4) as usize;
                        for c in 0..3 {
                            sum += p[c].abs_diff(rgba[i + c]) as u64;
                            n += 1;
                        }
                    }
                }
                worst = worst.max(sum as f64 / n as f64);
            }
        }
        worst
    }

    #[test]
    fn first_frame_is_keyframe_covering_surface() {
        let (w, h) = (640, 360);
        let mut enc = FrameEncoder::new(Quality::Balanced);
        let vf = enc.encode(CapturedFrame { width: w, height: h, rgba: synthetic(w, h, 0) }, meta()).unwrap().unwrap();
        assert!(vf.keyframe);
        assert_eq!((vf.width, vf.height), (w, h));
        assert_eq!(vf.codec, VideoCodec::Jpeg);
        let area: u64 = vf.rects.iter().map(|r| r.w as u64 * r.h as u64).sum();
        assert_eq!(area, (w * h) as u64);
        assert_eq!(vf.seq, 0);
    }

    #[test]
    fn unchanged_frame_yields_none_and_small_change_yields_small_rect() {
        let (w, h) = (640, 360);
        let base = synthetic(w, h, 0);
        let mut enc = FrameEncoder::new(Quality::Best);
        enc.encode(CapturedFrame { width: w, height: h, rgba: base.clone() }, meta()).unwrap().unwrap();
        assert!(enc.encode(CapturedFrame { width: w, height: h, rgba: base.clone() }, meta()).unwrap().is_none());

        let mut changed = base.clone();
        fill_rect(&mut changed, w, 300, 100, 20, 20, [255, 0, 0]);
        let vf = enc.encode(CapturedFrame { width: w, height: h, rgba: changed }, meta()).unwrap().unwrap();
        assert!(!vf.keyframe);
        assert_eq!(vf.seq, 1);
        assert_eq!(vf.rects.len(), 1);
        let r = &vf.rects[0];
        assert_eq!((r.x, r.y, r.w, r.h), (256, 64, 64, 64)); // tile (4, 1)
    }

    #[test]
    fn skipped_frames_never_lose_dirty_regions() {
        // Change A in frame 1 (never returned), change B in frame 2: the frame
        // returned for frame 2 must cover both A and B.
        let (w, h) = (1024, 512);
        let base = synthetic(w, h, 0);
        let mut enc = FrameEncoder::new(Quality::Best);
        enc.encode(CapturedFrame { width: w, height: h, rgba: base.clone() }, meta()).unwrap().unwrap();
        let mut f1 = base.clone();
        fill_rect(&mut f1, w, 10, 10, 30, 30, [0, 255, 0]);
        // frame 1 is captured but dropped (consumer busy) -> not passed to encoder
        let mut f2 = f1.clone();
        fill_rect(&mut f2, w, 900, 400, 30, 30, [0, 0, 255]);
        let vf = enc.encode(CapturedFrame { width: w, height: h, rgba: f2.clone() }, meta()).unwrap().unwrap();
        let covers = |x: u32, y: u32| vf.rects.iter().any(|r| x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h);
        assert!(covers(20, 20) && covers(910, 410));
    }

    #[test]
    fn delta_stream_reconstructs_frames_with_downscale() {
        // Viewer-side reconstruction after a sequence of deltas stays close to
        // a fresh downscale of the latest frame, i.e. no region is ever stale.
        let (w, h) = (2560, 1440);
        let mut enc = FrameEncoder::new(Quality::Speed); // -> 1280x720
        let mut cur = synthetic(w, h, 0);
        let mut canvas = image::RgbImage::new(1, 1);
        let vf = enc.encode(CapturedFrame { width: w, height: h, rgba: cur.clone() }, meta()).unwrap().unwrap();
        assert_eq!((vf.width, vf.height), (1280, 720));
        apply(&mut canvas, &vf);
        let edits = [(100, 100, 200, 50), (1800, 1200, 300, 200), (0, 0, 64, 64), (2400, 1300, 160, 140)];
        for (i, &(x, y, rw, rh)) in edits.iter().enumerate() {
            fill_rect(&mut cur, w, x, y, rw, rh, [(i * 60) as u8, 200, 30]);
            if i == 1 {
                continue; // simulate a skipped frame
            }
            let vf = enc.encode(CapturedFrame { width: w, height: h, rgba: cur.clone() }, meta()).unwrap().unwrap();
            assert!(!vf.keyframe);
            apply(&mut canvas, &vf);
        }
        // Reference: downscale of the final frame with the same scaler.
        let mut reference = vec![0u8; 1280 * 720 * 4];
        Scaler::new().resize(&cur, (w, h), &mut reference, (1280, 720)).unwrap();
        let delta_err = worst_block_mae(&canvas, &reference);
        // Baseline: the same frame sent as a fresh keyframe (pure JPEG error).
        let mut fresh = FrameEncoder::new(Quality::Speed);
        let key = fresh.encode(CapturedFrame { width: w, height: h, rgba: cur }, meta()).unwrap().unwrap();
        let mut key_canvas = image::RgbImage::new(1, 1);
        apply(&mut key_canvas, &key);
        let key_err = worst_block_mae(&key_canvas, &reference);
        // A stale (missed) region would be off by ~100 on average.
        assert!(delta_err <= key_err + 6.0, "delta reconstruction error {delta_err} vs keyframe {key_err}");
    }

    #[test]
    fn large_change_promotes_to_keyframe() {
        let (w, h) = (640, 384);
        let mut enc = FrameEncoder::new(Quality::Balanced);
        enc.encode(CapturedFrame { width: w, height: h, rgba: synthetic(w, h, 0) }, meta()).unwrap().unwrap();
        let vf = enc.encode(CapturedFrame { width: w, height: h, rgba: synthetic(w, h, 0x55) }, meta()).unwrap().unwrap();
        assert!(vf.keyframe);
    }

    #[test]
    fn keyframe_request_quality_and_resolution_changes() {
        let (w, h) = (1920, 1080);
        let f = synthetic(w, h, 1);
        let mut enc = FrameEncoder::new(Quality::Balanced);
        enc.encode(CapturedFrame { width: w, height: h, rgba: f.clone() }, meta()).unwrap().unwrap();

        enc.request_keyframe();
        let vf = enc.encode(CapturedFrame { width: w, height: h, rgba: f.clone() }, meta()).unwrap().unwrap();
        assert!(vf.keyframe);

        enc.set_quality(Quality::Speed);
        let vf = enc.encode(CapturedFrame { width: w, height: h, rgba: f.clone() }, meta()).unwrap().unwrap();
        assert!(vf.keyframe);
        assert_eq!((vf.width, vf.height), (1280, 720));

        let vf = enc.reencode_keyframe(meta()).unwrap().unwrap();
        assert!(vf.keyframe);
        assert_eq!((vf.width, vf.height), (1280, 720));

        let (w2, h2) = (800, 600);
        let vf = enc.encode(CapturedFrame { width: w2, height: h2, rgba: synthetic(w2, h2, 2) }, meta()).unwrap().unwrap();
        assert!(vf.keyframe);
        assert_eq!((vf.width, vf.height), (800, 600));
    }

    #[test]
    fn bad_frames_are_errors_not_panics() {
        let mut enc = FrameEncoder::new(Quality::Balanced);
        assert!(enc.encode(CapturedFrame { width: 0, height: 10, rgba: vec![] }, meta()).is_err());
        assert!(enc.encode(CapturedFrame { width: 10, height: 10, rgba: vec![0; 10] }, meta()).is_err());
        assert!(enc.encode(CapturedFrame { width: 100_000, height: 1, rgba: vec![] }, meta()).is_err());
        assert!(enc.reencode_keyframe(meta()).unwrap().is_none());
    }

    #[test]
    fn cursor_only_change_emits_empty_frame() {
        let (w, h) = (320, 200);
        let f = synthetic(w, h, 3);
        let mut enc = FrameEncoder::new(Quality::Best);
        let m = |c| FrameMeta { display: 0, captured_ms: 0, cursor: c, cursor_in_frame: false };
        enc.encode(CapturedFrame { width: w, height: h, rgba: f.clone() }, m(Some((0.5, 0.5)))).unwrap().unwrap();
        assert!(enc.encode(CapturedFrame { width: w, height: h, rgba: f.clone() }, m(Some((0.5, 0.5)))).unwrap().is_none());
        let vf = enc.encode(CapturedFrame { width: w, height: h, rgba: f }, m(Some((0.25, 0.75)))).unwrap().unwrap();
        assert!(vf.rects.is_empty());
        assert_eq!(vf.cursor, Some((80, 150)));
    }

    #[test]
    fn cursor_mapping() {
        assert_eq!(cursor_to_pixels((0.0, 0.0), (100, 50)), Some((0, 0)));
        assert_eq!(cursor_to_pixels((0.999, 0.999), (100, 50)), Some((99, 49)));
        assert_eq!(cursor_to_pixels((1.0, 0.5), (100, 50)), None);
        assert_eq!(cursor_to_pixels((-0.1, 0.5), (100, 50)), None);
        assert_eq!(cursor_to_pixels((f32::NAN, 0.5), (100, 50)), None);
    }
}
