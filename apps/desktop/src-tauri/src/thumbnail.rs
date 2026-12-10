//! Recent-session thumbnails: compose a keyframe's JPEG rects, scale to a
//! small width and return a `data:image/jpeg;base64,...` URL.
//! CPU-bound (one full-frame JPEG decode): run it on a blocking thread.
//!
//! The JPEGs come from the peer. kr-session validates frames before they reach
//! the sink; this module still defends itself:
//! * the frame surface is at most [`MAX_SIDE`]² and its RGB canvas fits [`MAX_ALLOC`];
//! * each rect is decoded with `image` limits (≤ [`MAX_SIDE`]² and an
//!   allocation budget, checked from the JPEG header *before* the pixel buffer
//!   is allocated);
//! * a rect whose JPEG size (SOF) differs from its `w×h`, or that lies outside
//!   the frame, is skipped.

use std::io::Cursor;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::{ColorType, DynamicImage, ImageDecoder, ImageError, Limits, RgbImage, imageops};
use kr_proto::session::{FrameRect, VideoCodec, VideoFrame};

pub const THUMBNAIL_WIDTH: u32 = 320;
const JPEG_QUALITY: u8 = 72;
/// Largest frame / JPEG side we decode.
pub const MAX_SIDE: u32 = 16_384;
/// Memory budget for one thumbnail: canvas plus the rect being decoded.
pub const MAX_ALLOC: u64 = 256 * 1024 * 1024;

/// Render `frame` (a JPEG keyframe) as a JPEG data URL at most `width` px wide.
pub fn render_data_url(frame: &VideoFrame, width: u32) -> Result<String, String> {
    let jpeg = render_jpeg(frame, width)?;
    Ok(format!("data:image/jpeg;base64,{}", STANDARD.encode(jpeg)))
}

fn render_jpeg(frame: &VideoFrame, width: u32) -> Result<Vec<u8>, String> {
    if frame.codec != VideoCodec::Jpeg {
        return Err("not a JPEG frame".into());
    }
    let (w, h) = (frame.width, frame.height);
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || frame.rects.is_empty() || width == 0 {
        return Err(format!("unusable frame {w}x{h} with {} rects", frame.rects.len()));
    }

    // Common case: one rect covering the whole surface; skip the canvas copy.
    let full = match frame.rects.as_slice() {
        [r] if r.x == 0 && r.y == 0 && r.w == w && r.h == h => {
            decode_rect(&r.data, r.w, r.h, MAX_ALLOC).map_err(|e| format!("rect skipped: {e}"))?
        }
        rects => {
            let canvas_bytes = rgb_bytes(w, h);
            if canvas_bytes > MAX_ALLOC {
                return Err(format!("frame {w}x{h} exceeds the thumbnail memory budget"));
            }
            let mut canvas = RgbImage::new(w, h);
            let mut drawn = 0usize;
            for r in rects {
                if !inside(r, w, h) {
                    log::debug!("thumbnail: rect {}x{}+{}+{} outside the {w}x{h} frame; skipped", r.w, r.h, r.x, r.y);
                    continue;
                }
                match decode_rect(&r.data, r.w, r.h, MAX_ALLOC - canvas_bytes) {
                    Ok(tile) => {
                        imageops::replace(&mut canvas, &tile, i64::from(r.x), i64::from(r.y));
                        drawn += 1;
                    }
                    Err(e) => log::debug!("thumbnail: rect skipped: {e}"),
                }
            }
            if drawn == 0 {
                return Err("no usable rects".into());
            }
            canvas
        }
    };

    let tw = width.min(full.width());
    let th = ((u64::from(full.height()) * u64::from(tw)) / u64::from(full.width())).max(1) as u32;
    let small = imageops::thumbnail(&full, tw, th);
    drop(full);

    let mut out = Vec::with_capacity(16 * 1024);
    JpegEncoder::new_with_quality(&mut out, JPEG_QUALITY).encode_image(&small).map_err(|e| format!("encode: {e}"))?;
    Ok(out)
}

fn rgb_bytes(w: u32, h: u32) -> u64 {
    u64::from(w) * u64::from(h) * 3
}

fn inside(r: &FrameRect, w: u32, h: u32) -> bool {
    r.w > 0
        && r.h > 0
        && u64::from(r.x) + u64::from(r.w) <= u64::from(w)
        && u64::from(r.y) + u64::from(r.h) <= u64::from(h)
}

#[derive(Debug)]
pub(crate) enum RectError {
    /// The JPEG's SOF size is not the rect's `w×h`.
    SizeMismatch { jpeg: (u32, u32), rect: (u32, u32) },
    /// Unreadable, or over the size / allocation limits (`ImageError::Limits`).
    Image(ImageError),
}

impl From<ImageError> for RectError {
    fn from(e: ImageError) -> Self {
        Self::Image(e)
    }
}

impl std::fmt::Display for RectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::SizeMismatch { jpeg, rect } => {
                write!(f, "JPEG is {}x{} but the rect is {}x{}", jpeg.0, jpeg.1, rect.0, rect.1)
            }
            Self::Image(e) => write!(f, "{e}"),
        }
    }
}

/// Decode one rect's JPEG. Only the header is parsed until the size limits,
/// the SOF-vs-rect check and the allocation budget have passed.
pub(crate) fn decode_rect(data: &[u8], w: u32, h: u32, budget: u64) -> Result<RgbImage, RectError> {
    let mut decoder = JpegDecoder::new(Cursor::new(data))?;
    let (jw, jh) = decoder.dimensions();

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(budget.min(MAX_ALLOC));
    limits.check_dimensions(jw, jh)?;

    if (jw, jh) != (w, h) {
        return Err(RectError::SizeMismatch { jpeg: (jw, jh), rect: (w, h) });
    }

    // The decoded buffer, plus the RGB copy when the JPEG isn't RGB (grayscale).
    let convert = if decoder.color_type() == ColorType::Rgb8 { 0 } else { rgb_bytes(jw, jh) };
    limits.reserve(decoder.total_bytes().saturating_add(convert))?;
    decoder.set_limits(limits)?;
    Ok(DynamicImage::from_decoder(decoder)?.into_rgb8())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::error::LimitErrorKind;
    use image::{GenericImageView, ImageFormat, Rgb};

    fn jpeg(w: u32, h: u32, color: [u8; 3]) -> Vec<u8> {
        let img = RgbImage::from_pixel(w, h, Rgb(color));
        let mut out = Vec::new();
        JpegEncoder::new_with_quality(&mut out, 90).encode_image(&img).unwrap();
        out
    }

    fn frame(width: u32, height: u32, rects: Vec<FrameRect>) -> VideoFrame {
        VideoFrame {
            seq: 1,
            display: 0,
            width,
            height,
            codec: VideoCodec::Jpeg,
            keyframe: true,
            captured_ms: 0,
            rects,
            cursor: None,
            cursor_in_frame: false,
        }
    }

    fn decode_url(url: &str) -> image::DynamicImage {
        let b64 = url.strip_prefix("data:image/jpeg;base64,").expect("jpeg data url");
        let bytes = STANDARD.decode(b64).unwrap();
        image::load_from_memory_with_format(&bytes, ImageFormat::Jpeg).unwrap()
    }

    #[test]
    fn single_full_rect() {
        let f = frame(1280, 800, vec![FrameRect { x: 0, y: 0, w: 1280, h: 800, data: jpeg(1280, 800, [200, 30, 30]) }]);
        let img = decode_url(&render_data_url(&f, THUMBNAIL_WIDTH).unwrap());
        assert_eq!(img.dimensions(), (320, 200));
        let px = img.to_rgb8().get_pixel(160, 100).0;
        assert!(px[0] > 150 && px[1] < 80, "{px:?}");
    }

    #[test]
    fn composes_multiple_rects() {
        // left half green, right half blue
        let f = frame(
            640,
            480,
            vec![
                FrameRect { x: 0, y: 0, w: 320, h: 480, data: jpeg(320, 480, [20, 200, 20]) },
                FrameRect { x: 320, y: 0, w: 320, h: 480, data: jpeg(320, 480, [20, 20, 200]) },
            ],
        );
        let img = decode_url(&render_data_url(&f, 160).unwrap()).to_rgb8();
        assert_eq!(img.dimensions(), (160, 120));
        let left = img.get_pixel(20, 60).0;
        let right = img.get_pixel(140, 60).0;
        assert!(left[1] > 150 && left[2] < 80, "{left:?}");
        assert!(right[2] > 150 && right[1] < 80, "{right:?}");
    }

    #[test]
    fn small_frames_are_not_upscaled() {
        let f = frame(100, 50, vec![FrameRect { x: 0, y: 0, w: 100, h: 50, data: jpeg(100, 50, [1, 2, 3]) }]);
        assert_eq!(decode_url(&render_data_url(&f, THUMBNAIL_WIDTH).unwrap()).dimensions(), (100, 50));
    }

    #[test]
    fn rejects_unusable_frames() {
        let mut f = frame(0, 0, vec![]);
        assert!(render_data_url(&f, 320).is_err());
        f = frame(64, 64, vec![FrameRect { x: 0, y: 0, w: 64, h: 64, data: vec![1, 2, 3] }]);
        assert!(render_data_url(&f, 320).is_err());
        f = frame(64, 64, vec![FrameRect { x: 0, y: 0, w: 64, h: 64, data: jpeg(64, 64, [0, 0, 0]) }]);
        f.codec = VideoCodec::H264;
        assert!(render_data_url(&f, 320).is_err());
    }

    /// A valid small JPEG whose SOF header claims `w×h` (scan data is not
    /// touched: only the header must be read before the limits reject it).
    fn jpeg_claiming(w: u16, h: u16) -> Vec<u8> {
        let mut data = jpeg(16, 8, [9, 9, 9]);
        let sof = data.windows(2).position(|m| m == [0xFF, 0xC0]).expect("baseline SOF0");
        data[sof + 5..sof + 7].copy_from_slice(&h.to_be_bytes());
        data[sof + 7..sof + 9].copy_from_slice(&w.to_be_bytes());
        data
    }

    fn is_limit_error(e: &RectError) -> bool {
        matches!(e, RectError::Image(ImageError::Limits(l))
            if matches!(l.kind(), LimitErrorKind::DimensionError | LimitErrorKind::InsufficientMemory))
    }

    #[test]
    fn oversized_jpeg_hits_the_dimension_limit() {
        let data = jpeg_claiming(20_000, 8);
        let err = decode_rect(&data, 20_000, 8, MAX_ALLOC).unwrap_err();
        assert!(is_limit_error(&err), "{err}");
        assert!(matches!(&err, RectError::Image(ImageError::Limits(l)) if l.kind() == LimitErrorKind::DimensionError));
    }

    #[test]
    fn huge_jpeg_hits_the_allocation_limit_before_allocating() {
        // 12000² fits the side limit but needs ~412 MiB of RGB.
        let data = jpeg_claiming(12_000, 12_000);
        let err = decode_rect(&data, 12_000, 12_000, MAX_ALLOC).unwrap_err();
        assert!(
            matches!(&err, RectError::Image(ImageError::Limits(l)) if l.kind() == LimitErrorKind::InsufficientMemory),
            "{err}"
        );
        // a smaller remaining budget (canvas already allocated) is honoured too
        let small = jpeg(64, 64, [1, 2, 3]);
        assert!(decode_rect(&small, 64, 64, 64 * 64 * 3 - 1).is_err());
        assert!(decode_rect(&small, 64, 64, 64 * 64 * 3).is_ok());
    }

    #[test]
    fn sof_size_must_match_the_rect() {
        let data = jpeg(64, 64, [1, 2, 3]);
        let err = decode_rect(&data, 32, 32, MAX_ALLOC).unwrap_err();
        assert!(matches!(err, RectError::SizeMismatch { jpeg: (64, 64), rect: (32, 32) }), "{err}");

        // the mismatched (and an out-of-frame) rect is skipped, the good one drawn
        let f = frame(
            64,
            64,
            vec![
                FrameRect { x: 0, y: 0, w: 32, h: 64, data: jpeg(32, 64, [20, 200, 20]) },
                FrameRect { x: 32, y: 0, w: 32, h: 64, data: jpeg(64, 64, [200, 20, 20]) },
                FrameRect { x: 60, y: 0, w: 32, h: 64, data: jpeg(32, 64, [200, 20, 20]) },
            ],
        );
        let img = decode_url(&render_data_url(&f, 64).unwrap()).to_rgb8();
        let left = img.get_pixel(10, 32).0;
        let right = img.get_pixel(50, 32).0;
        assert!(left[1] > 150, "{left:?}");
        assert!(right[0] < 60 && right[1] < 60, "skipped rect left black: {right:?}");

        // a frame whose only rect mismatches yields no thumbnail
        let f = frame(64, 64, vec![FrameRect { x: 0, y: 0, w: 64, h: 64, data: jpeg(32, 32, [1, 2, 3]) }]);
        assert!(render_data_url(&f, 64).is_err());
    }

    #[test]
    fn oversized_frames_are_rejected_without_a_canvas() {
        // side limit
        let f = frame(20_000, 8, vec![FrameRect { x: 0, y: 0, w: 16, h: 8, data: jpeg(16, 8, [0, 0, 0]) }]);
        assert!(render_data_url(&f, 320).is_err());
        // 16000² RGB canvas (~732 MiB) exceeds the budget
        let f = frame(16_000, 16_000, vec![FrameRect { x: 0, y: 0, w: 16, h: 8, data: jpeg(16, 8, [0, 0, 0]) }]);
        let err = render_data_url(&f, 320).unwrap_err();
        assert!(err.contains("memory budget"), "{err}");
    }
}
