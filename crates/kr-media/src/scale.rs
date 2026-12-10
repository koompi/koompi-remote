//! Downscaling with `fast_image_resize` (NEON on aarch64, SSE4.1/AVX2 on x86).
//!
//! fast_image_resize clips the filter window to the *whole source image*, not to
//! the crop box, so resizing a crop box into the matching sub-rectangle of the
//! destination yields the same pixels as a full resize. That lets us
//! - resize only the dirty regions of a delta frame, and
//! - resize keyframes in parallel horizontal bands.

use fast_image_resize::images::{CroppedImageMut, Image, ImageRef};
use fast_image_resize::{FilterType, PixelType, ResizeAlg, ResizeOptions, Resizer};

use crate::MediaError;
use crate::tiles::PixelRect;

/// Output pixels a single changed source pixel can influence with the bilinear
/// (triangle) filter, plus one for rounding. Used to pad dirty rects.
pub(crate) const FILTER_PAD: u32 = 2;

/// Below this many output rows per band, parallel resizing is not worth it.
const MIN_BAND_ROWS: u32 = 96;

fn options() -> ResizeOptions {
    // Bilinear convolution is antialiased when downscaling (kernel is stretched
    // by the ratio) and is the cheapest filter that keeps small text legible.
    // Screen pixels are opaque: skip alpha mul/div.
    ResizeOptions::new().resize_alg(ResizeAlg::Convolution(FilterType::Bilinear)).use_alpha(false)
}

fn rerr(e: impl std::fmt::Display) -> MediaError {
    MediaError::Resize(e.to_string())
}

/// Source crop box (floats) that maps exactly onto output rows/cols `r`.
fn crop_for(r: &PixelRect, (sw, sh): (u32, u32), (dw, dh): (u32, u32)) -> (f64, f64, f64, f64) {
    let fx = sw as f64 / dw as f64;
    let fy = sh as f64 / dh as f64;
    let left = r.x as f64 * fx;
    let top = r.y as f64 * fy;
    let width = (r.w as f64 * fx).min(sw as f64 - left);
    let height = (r.h as f64 * fy).min(sh as f64 - top);
    (left, top, width, height)
}

/// Reusable RGBA8 resizer (keeps its scratch buffers between frames).
pub(crate) struct Scaler {
    resizer: Resizer,
    options: ResizeOptions,
}

impl Scaler {
    pub(crate) fn new() -> Self {
        Self { resizer: Resizer::new(), options: options() }
    }

    /// Resize tightly packed RGBA8 `src` (`sw × sh`) into `dst` (`dw × dh`).
    pub(crate) fn resize(
        &mut self,
        src: &[u8],
        (sw, sh): (u32, u32),
        dst: &mut [u8],
        (dw, dh): (u32, u32),
    ) -> Result<(), MediaError> {
        let src_img = ImageRef::new(sw, sh, src, PixelType::U8x4).map_err(rerr)?;
        let mut dst_img = Image::from_slice_u8(dw, dh, dst, PixelType::U8x4).map_err(rerr)?;
        self.resizer.resize(&src_img, &mut dst_img, &self.options).map_err(rerr)
    }

    /// Recompute only output rect `r` of `dst` (identical to a full resize there).
    pub(crate) fn resize_region(
        &mut self,
        src: &[u8],
        src_size: (u32, u32),
        dst: &mut [u8],
        dst_size: (u32, u32),
        r: PixelRect,
    ) -> Result<(), MediaError> {
        if r.w == 0 || r.h == 0 {
            return Ok(());
        }
        let src_img = ImageRef::new(src_size.0, src_size.1, src, PixelType::U8x4).map_err(rerr)?;
        let mut dst_img = Image::from_slice_u8(dst_size.0, dst_size.1, dst, PixelType::U8x4).map_err(rerr)?;
        let mut sub = CroppedImageMut::new(&mut dst_img, r.x, r.y, r.w, r.h).map_err(rerr)?;
        let (l, t, w, h) = crop_for(&r, src_size, dst_size);
        let opts = self.options.crop(l, t, w, h);
        self.resizer.resize(&src_img, &mut sub, &opts).map_err(rerr)
    }
}

/// Full resize split into horizontal bands resized on up to `threads` threads.
pub(crate) fn resize_parallel(
    src: &[u8],
    src_size: (u32, u32),
    dst: &mut [u8],
    dst_size: (u32, u32),
    threads: usize,
    scaler: &mut Scaler,
) -> Result<(), MediaError> {
    let (dw, dh) = dst_size;
    let bands = (threads as u32).min(dh / MIN_BAND_ROWS).max(1);
    if bands == 1 {
        return scaler.resize(src, src_size, dst, dst_size);
    }
    let needed = dw as usize * dh as usize * 4;
    if dst.len() < needed {
        return Err(MediaError::Resize("destination buffer too small".into()));
    }
    let band_rows = dh.div_ceil(bands);
    let row_bytes = dw as usize * 4;
    let src_img = ImageRef::new(src_size.0, src_size.1, src, PixelType::U8x4).map_err(rerr)?;
    let src_img = &src_img;
    let results: Vec<Result<(), MediaError>> = std::thread::scope(|s| {
        let mut handles = Vec::new();
        let mut inline = Vec::new();
        for (i, chunk) in dst[..needed].chunks_mut(band_rows as usize * row_bytes).enumerate() {
            let y0 = i as u32 * band_rows;
            let h = (chunk.len() / row_bytes) as u32;
            let job = move || -> Result<(), MediaError> {
                let mut band = Image::from_slice_u8(dw, h, chunk, PixelType::U8x4).map_err(rerr)?;
                let (l, t, w, hh) = crop_for(&PixelRect { x: 0, y: y0, w: dw, h }, src_size, dst_size);
                let opts = options().crop(l, t, w, hh);
                Resizer::new().resize(src_img, &mut band, &opts).map_err(rerr)
            };
            if i == 0 {
                inline.push(job);
                continue;
            }
            match std::thread::Builder::new().name("kr-resize".into()).spawn_scoped(s, job) {
                Ok(h) => handles.push(h),
                Err(e) => return vec![Err(MediaError::Io(e))],
            }
        }
        let mut out: Vec<Result<(), MediaError>> = inline.into_iter().map(|mut j| j()).collect();
        for h in handles {
            out.push(h.join().unwrap_or_else(|_| Err(MediaError::Resize("resize worker panicked".into()))));
        }
        out
    });
    results.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn noisy(w: u32, h: u32) -> Vec<u8> {
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        let mut s = 0x1234_5678u32;
        for _ in 0..w * h {
            s ^= s << 13;
            s ^= s >> 17;
            s ^= s << 5;
            v.extend_from_slice(&[s as u8, (s >> 8) as u8, (s >> 16) as u8, 255]);
        }
        v
    }

    fn max_abs_diff(a: &[u8], b: &[u8]) -> u8 {
        a.iter().zip(b).map(|(x, y)| x.abs_diff(*y)).max().unwrap_or(0)
    }

    #[test]
    fn region_resize_matches_full_resize() {
        let (src, dst) = ((3024, 1964), (1920, 1247));
        let img = noisy(src.0, src.1);
        let mut full = vec![0u8; (dst.0 * dst.1 * 4) as usize];
        Scaler::new().resize(&img, src, &mut full, dst).unwrap();

        let mut partial = full.clone();
        let rects = [
            PixelRect { x: 0, y: 0, w: 50, h: 40 },
            PixelRect { x: 700, y: 333, w: 129, h: 77 },
            PixelRect { x: 1870, y: 1200, w: 50, h: 47 },
        ];
        // Scribble over the rects, then recompute them regionally.
        for r in &rects {
            for y in r.y..r.y + r.h {
                let s = ((y * dst.0 + r.x) * 4) as usize;
                partial[s..s + (r.w * 4) as usize].fill(0);
            }
        }
        let mut sc = Scaler::new();
        for r in &rects {
            sc.resize_region(&img, src, &mut partial, dst, *r).unwrap();
        }
        assert!(max_abs_diff(&full, &partial) <= 1, "regional resize differs from full resize");
    }

    #[test]
    fn parallel_resize_matches_full_resize() {
        for (src, dst) in [((3024, 1964), (1280, 831)), ((1920, 1080), (1280, 720)), ((700, 500), (600, 429))] {
            let img = noisy(src.0, src.1);
            let mut full = vec![0u8; (dst.0 * dst.1 * 4) as usize];
            Scaler::new().resize(&img, src, &mut full, dst).unwrap();
            let mut par = vec![7u8; full.len()];
            resize_parallel(&img, src, &mut par, dst, 8, &mut Scaler::new()).unwrap();
            assert!(max_abs_diff(&full, &par) <= 1, "{src:?}->{dst:?}");
        }
    }

    #[test]
    fn bad_buffers_error() {
        let mut dst = vec![0u8; 10];
        assert!(Scaler::new().resize(&[0u8; 16], (2, 2), &mut dst, (2, 2)).is_err());
        assert!(resize_parallel(&[0u8; 16], (2, 2), &mut dst, (1000, 1000), 4, &mut Scaler::new()).is_err());
    }
}
