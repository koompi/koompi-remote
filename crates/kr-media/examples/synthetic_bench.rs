//! Encoder benchmark on synthetic desktop-like frames (no screen capture).
//!
//! ```sh
//! CARGO_TARGET_DIR=target/media cargo run --release -p kr-media --example synthetic_bench
//! ```

use std::time::{Duration, Instant};

use kr_media::{CapturedFrame, FrameEncoder, FrameMeta};
use kr_proto::session::Quality;

const RUNS: usize = 15;

/// Desktop-ish frame: gradient wallpaper, a few "windows" with title bars and
/// dense pseudo-random "text" (the hardest content for JPEG).
fn desktop(w: u32, h: u32, seed: u32) -> Vec<u8> {
    let mut v = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            let i = ((y * w + x) * 4) as usize;
            v[i] = (40 + x * 60 / w) as u8;
            v[i + 1] = (70 + y * 80 / h) as u8;
            v[i + 2] = 140;
            v[i + 3] = 255;
        }
    }
    let windows = [(0.05, 0.08, 0.5, 0.6), (0.45, 0.3, 0.5, 0.6), (0.1, 0.72, 0.3, 0.25)];
    let mut rng = seed.wrapping_mul(2_654_435_761).max(1);
    for (k, &(fx, fy, fw, fh)) in windows.iter().enumerate() {
        let (x0, y0) = ((fx * w as f64) as u32, (fy * h as f64) as u32);
        let (ww, wh) = (((fw * w as f64) as u32).min(w - x0), ((fh * h as f64) as u32).min(h - y0));
        for y in y0..y0 + wh {
            for x in x0..x0 + ww {
                let i = ((y * w + x) * 4) as usize;
                let title = y < y0 + 28;
                let in_text_line = !title && (y - y0 - 28) % 18 < 11 && x > x0 + 12 && x < x0 + ww - 12;
                let rgb = if title {
                    [220, 222, 228]
                } else if in_text_line {
                    rng ^= rng << 13;
                    rng ^= rng >> 17;
                    rng ^= rng << 5;
                    if rng.is_multiple_of(3) { [30, 30, 35] } else { [250, 250, 250] }
                } else {
                    [250, 250, 250]
                };
                v[i..i + 3].copy_from_slice(&rgb);
                if k == 2 && !title {
                    v[i + 2] = 200; // tinted window
                }
            }
        }
    }
    v
}

/// Flip a few tiles worth of pixels (typing / cursor blink / small UI update).
fn small_change(buf: &mut [u8], w: u32, round: u32) {
    for (tx, ty) in [(5u32, 5u32), (6, 5), (20, 10)] {
        for y in ty * 64 + 10..ty * 64 + 30 {
            for x in tx * 64 + 8..tx * 64 + 40 {
                let i = ((y * w + x) * 4) as usize;
                buf[i] = buf[i].wrapping_add(37 + round as u8);
            }
        }
    }
}

/// Repaint a 480×360 region (e.g. a scrolled panel or video).
fn medium_change(buf: &mut [u8], w: u32, round: u32) {
    for y in 300..660 {
        for x in 700..1180 {
            let i = ((y * w + x) * 4) as usize;
            buf[i + 1] = buf[i + 1].wrapping_add(17 + round as u8);
        }
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.total_cmp(b));
    v[v.len() / 2]
}

struct Row {
    total: f64,
    diff: f64,
    resize: f64,
    encode: f64,
    bytes: usize,
    rects: usize,
}

fn run_case(name: &str, w: u32, h: u32, q: Quality, threads: Option<usize>, change: Option<fn(&mut [u8], u32, u32)>) {
    let base = desktop(w, h, 1);
    let meta = FrameMeta::default();
    let mut rows = Vec::new();
    for round in 0..RUNS as u32 {
        let mut enc = FrameEncoder::new(q);
        if let Some(t) = threads {
            enc.set_threads(t);
        }
        let first = CapturedFrame { width: w, height: h, rgba: base.clone() };
        let t = Instant::now();
        let key = enc.encode(first, meta).expect("encode").expect("keyframe");
        let key_total = t.elapsed();
        let (total, frame) = match change {
            None => (key_total, key),
            Some(f) => {
                let mut next = base.clone();
                f(&mut next, w, round);
                let t = Instant::now();
                let d = enc.encode(CapturedFrame { width: w, height: h, rgba: next }, meta).expect("encode").expect("delta");
                (t.elapsed(), d)
            }
        };
        let s = enc.last_stats();
        rows.push(Row {
            total: ms(total),
            diff: ms(s.diff),
            resize: ms(s.resize),
            encode: ms(s.encode),
            bytes: frame.rects.iter().map(|r| r.data.len()).sum(),
            rects: frame.rects.len(),
        });
    }
    let m = |f: fn(&Row) -> f64| median(rows.iter().map(f).collect());
    let out = FrameEncoder::new(q).preset().output_size(w, h);
    println!(
        "{name:<44} {:>5}x{:<5} total {:>6.2} ms | diff {:>5.2} resize {:>5.2} encode {:>6.2} | {:>7} B in {:>2} rects",
        out.0,
        out.1,
        m(|r| r.total),
        m(|r| r.diff),
        m(|r| r.resize),
        m(|r| r.encode),
        rows[0].bytes,
        rows[0].rects,
    );
}

fn compare_encoders(w: u32, h: u32, quality: u8) {
    // image's JPEG encoder only takes RGB, so both get the same RGB input.
    let img: Vec<u8> = desktop(w, h, 1).as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut a = Vec::new();
    let mut b = Vec::new();
    let (mut size_a, mut size_b) = (0, 0);
    for _ in 0..RUNS {
        let mut out = Vec::new();
        let t = Instant::now();
        let mut e = jpeg_encoder::Encoder::new(&mut out, quality);
        e.set_sampling_factor(jpeg_encoder::SamplingFactor::R_4_2_0);
        e.encode(&img, w as u16, h as u16, jpeg_encoder::ColorType::Rgb).unwrap();
        a.push(ms(t.elapsed()));
        size_a = out.len();

        let mut out = Vec::new();
        let t = Instant::now();
        let e = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
        image::ImageEncoder::write_image(e, &img, w, h, image::ExtendedColorType::Rgb8).unwrap();
        b.push(ms(t.elapsed()));
        size_b = out.len();
    }
    println!(
        "single-thread {w}x{h} q{quality}: jpeg-encoder {:.2} ms ({size_a} B) | image::JpegEncoder {:.2} ms ({size_b} B)",
        median(a),
        median(b)
    );
}

fn diff_only(w: u32, h: u32) {
    let a = desktop(w, h, 1);
    let b = a.clone();
    let mut enc = FrameEncoder::new(Quality::Best);
    enc.encode(CapturedFrame { width: w, height: h, rgba: a }, FrameMeta::default()).unwrap();
    let mut v = Vec::new();
    for _ in 0..RUNS {
        let t = Instant::now();
        let r = enc.encode(CapturedFrame { width: w, height: h, rgba: b.clone() }, FrameMeta::default()).unwrap();
        v.push(ms(t.elapsed()));
        assert!(r.is_none());
    }
    println!("unchanged {w}x{h} frame (diff only, nothing sent): {:.2} ms", median(v));
}

fn main() {
    println!(
        "kr-media synthetic bench — {} runs/case, median, {} cpus\n",
        RUNS,
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
    );
    compare_encoders(1920, 1080, 70);
    compare_encoders(1920, 1080, 50);
    println!();
    diff_only(1920, 1080);
    diff_only(3024, 1964);
    println!();
    run_case("1080p Balanced keyframe", 1920, 1080, Quality::Balanced, None, None);
    run_case("1080p Balanced keyframe (1 thread)", 1920, 1080, Quality::Balanced, Some(1), None);
    run_case("1080p Balanced small change (3 tiles)", 1920, 1080, Quality::Balanced, None, Some(small_change));
    run_case("1080p Balanced 480x360 change", 1920, 1080, Quality::Balanced, None, Some(medium_change));
    run_case("1080p Speed keyframe", 1920, 1080, Quality::Speed, None, None);
    run_case("1080p Speed small change", 1920, 1080, Quality::Speed, None, Some(small_change));
    run_case("1080p Best keyframe (4:4:4)", 1920, 1080, Quality::Best, None, None);
    run_case("1080p Best small change", 1920, 1080, Quality::Best, None, Some(small_change));
    println!();
    run_case("Retina 3024x1964 Speed keyframe", 3024, 1964, Quality::Speed, None, None);
    run_case("Retina 3024x1964 Speed small change", 3024, 1964, Quality::Speed, None, Some(small_change));
    run_case("Retina 3024x1964 Balanced keyframe", 3024, 1964, Quality::Balanced, None, None);
    run_case("Retina 3024x1964 Balanced small change", 3024, 1964, Quality::Balanced, None, Some(small_change));
    run_case("Retina 3024x1964 Best keyframe", 3024, 1964, Quality::Best, None, None);
    run_case("Retina 3024x1964 Best small change", 3024, 1964, Quality::Best, None, Some(small_change));
    run_case("4K 3840x2160 Balanced keyframe", 3840, 2160, Quality::Balanced, None, None);
}
