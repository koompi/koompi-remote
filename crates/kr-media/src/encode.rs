//! Baseline JPEG encoding of surface regions, parallelised across rects.

use std::cmp::Reverse;

use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use kr_proto::session::FrameRect;

use crate::MediaError;
use crate::tiles::PixelRect;

/// Below this many pixels in total, encoding on the calling thread is cheaper
/// than spawning workers.
const PARALLEL_MIN_PIXELS: u64 = 96 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct JpegParams {
    pub quality: u8,
    pub chroma_444: bool,
}

/// Encode `r` of a tightly packed RGBA8 surface `surf_w` pixels wide.
pub(crate) fn encode_rect(
    surface: &[u8],
    surf_w: u32,
    r: PixelRect,
    p: JpegParams,
    scratch: &mut Vec<u8>,
) -> Result<Vec<u8>, MediaError> {
    if r.w == 0 || r.h == 0 || r.w > u16::MAX as u32 || r.h > u16::MAX as u32 || r.x + r.w > surf_w {
        return Err(MediaError::Encode(format!("bad rect {r:?} for surface width {surf_w}")));
    }
    let stride = surf_w as usize * 4;
    let row = r.w as usize * 4;
    let (x, y, h) = (r.x as usize, r.y as usize, r.h as usize);
    if surface.len() < (y + h) * stride {
        return Err(MediaError::Encode(format!("rect {r:?} outside surface")));
    }
    let data: &[u8] = if r.x == 0 && r.w == surf_w {
        // Full-width strip: already contiguous.
        &surface[y * stride..(y + h) * stride]
    } else {
        scratch.clear();
        scratch.reserve(row * h);
        for yy in y..y + h {
            let s = yy * stride + x * 4;
            scratch.extend_from_slice(&surface[s..s + row]);
        }
        scratch.as_slice()
    };
    // ~0.15–0.3 bytes/pixel is typical for screen content at q50..85.
    let mut out = Vec::with_capacity((r.w as usize * h) / 4 + 1024);
    let mut enc = Encoder::new(&mut out, p.quality.clamp(1, 100));
    enc.set_sampling_factor(if p.chroma_444 { SamplingFactor::R_4_4_4 } else { SamplingFactor::R_4_2_0 });
    enc.encode(data, r.w as u16, r.h as u16, ColorType::Rgba)
        .map_err(|e| MediaError::Encode(e.to_string()))?;
    Ok(out)
}

/// Encode all `rects`, using up to `threads` threads. Output order matches `rects`.
pub(crate) fn encode_rects(
    surface: &[u8],
    surf_w: u32,
    rects: &[PixelRect],
    p: JpegParams,
    threads: usize,
) -> Result<Vec<FrameRect>, MediaError> {
    let total: u64 = rects.iter().map(PixelRect::area).sum();
    let workers = threads.min(rects.len()).max(1);
    let mut encoded: Vec<Option<Result<Vec<u8>, MediaError>>> = (0..rects.len()).map(|_| None).collect();

    if workers == 1 || total < PARALLEL_MIN_PIXELS {
        let mut scratch = Vec::new();
        for (i, r) in rects.iter().enumerate() {
            encoded[i] = Some(encode_rect(surface, surf_w, *r, p, &mut scratch));
        }
    } else {
        // Longest-processing-time-first assignment by area.
        let mut order: Vec<usize> = (0..rects.len()).collect();
        order.sort_by_key(|&i| Reverse(rects[i].area()));
        let mut buckets: Vec<Vec<usize>> = vec![Vec::new(); workers];
        let mut load = vec![0u64; workers];
        for i in order {
            let w = (0..workers).min_by_key(|&w| load[w]).unwrap_or(0);
            buckets[w].push(i);
            load[w] += rects[i].area();
        }
        let run = |bucket: &[usize]| {
            let mut scratch = Vec::new();
            bucket.iter().map(|&i| (i, encode_rect(surface, surf_w, rects[i], p, &mut scratch))).collect::<Vec<_>>()
        };
        let (local, spawned): (&[usize], &[Vec<usize>]) = match buckets.split_last() {
            Some((l, rest)) => (l.as_slice(), rest),
            None => (&[], &[]),
        };
        std::thread::scope(|s| {
            let mut handles = Vec::with_capacity(spawned.len());
            let mut inline: Vec<&[usize]> = vec![local];
            for b in spawned {
                let b = b.as_slice();
                match std::thread::Builder::new().name("kr-jpeg".into()).spawn_scoped(s, move || run(b)) {
                    Ok(h) => handles.push(h),
                    // Could not spawn: do it ourselves.
                    Err(_) => inline.push(b),
                }
            }
            for b in inline {
                for (i, res) in run(b) {
                    encoded[i] = Some(res);
                }
            }
            for h in handles {
                if let Ok(results) = h.join() {
                    for (i, res) in results {
                        encoded[i] = Some(res);
                    }
                }
            }
        });
    }

    let mut out = Vec::with_capacity(rects.len());
    for (r, e) in rects.iter().zip(encoded) {
        let data = e.unwrap_or_else(|| Err(MediaError::Encode("encoder worker panicked".into())))?;
        out.push(FrameRect { x: r.x, y: r.y, w: r.w, h: r.h, data });
    }
    Ok(out)
}

/// Worker threads to use for encoding (bounded so a host does not starve its UI).
pub(crate) fn default_threads() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: u32, h: u32) -> Vec<u8> {
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                v.extend_from_slice(&[(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8, 255]);
            }
        }
        v
    }

    fn decode(jpeg: &[u8]) -> image::RgbImage {
        image::load_from_memory_with_format(jpeg, image::ImageFormat::Jpeg).expect("valid jpeg").to_rgb8()
    }

    #[test]
    fn encodes_subrect_with_correct_size_and_content() {
        let (w, h) = (300, 200);
        let surf = gradient(w, h);
        let r = PixelRect { x: 100, y: 50, w: 70, h: 33 };
        let p = JpegParams { quality: 90, chroma_444: true };
        let jpeg = encode_rect(&surf, w, r, p, &mut Vec::new()).unwrap();
        assert_eq!(&jpeg[..2], &[0xFF, 0xD8]);
        let img = decode(&jpeg);
        assert_eq!(img.dimensions(), (70, 33));
        // Check a pixel roughly matches the source (JPEG is lossy).
        let px = img.get_pixel(10, 10);
        let src = (((50 + 10) * w + 100 + 10) * 4) as usize;
        for c in 0..3 {
            assert!((px[c] as i32 - surf[src + c] as i32).abs() < 12, "channel {c}");
        }
    }

    #[test]
    fn rejects_out_of_bounds_rects() {
        let surf = gradient(64, 64);
        let p = JpegParams { quality: 70, chroma_444: false };
        assert!(encode_rect(&surf, 64, PixelRect { x: 60, y: 0, w: 10, h: 10 }, p, &mut Vec::new()).is_err());
        assert!(encode_rect(&surf, 64, PixelRect { x: 0, y: 60, w: 10, h: 10 }, p, &mut Vec::new()).is_err());
        assert!(encode_rect(&surf, 64, PixelRect { x: 0, y: 0, w: 0, h: 10 }, p, &mut Vec::new()).is_err());
    }

    #[test]
    fn parallel_and_sequential_agree() {
        let (w, h) = (640, 480);
        let surf = gradient(w, h);
        let rects = crate::tiles::full_frame_strips(w, h, 6);
        let p = JpegParams { quality: 70, chroma_444: false };
        let par = encode_rects(&surf, w, &rects, p, 6).unwrap();
        let seq = encode_rects(&surf, w, &rects, p, 1).unwrap();
        assert_eq!(par, seq);
        assert_eq!(par.len(), rects.len());
        for (fr, r) in par.iter().zip(&rects) {
            assert_eq!((fr.x, fr.y, fr.w, fr.h), (r.x, r.y, r.w, r.h));
        }
    }
}
