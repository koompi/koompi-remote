//! The remote screen: decodes JPEG rectangles into one RGBA surface that the
//! native view reads tile by tile.
//!
//! Decoding runs on its own thread, so a slow phone delays neither input nor
//! pings. The queue holds as many frames as the host may leave unacknowledged;
//! once it is full the sink waits, the acknowledgement waits with it, and the
//! host slows down (ARCHITECTURE §5.3).
//!
//! The view polls [`Screen::info`] once per display refresh and copies only the
//! tiles whose generation is newer than the one it drew.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};

use kr_profile::store::lock;
use kr_session::{FrameRect, VideoFrame, VideoSink};
use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

/// Side of a square tile, in pixels. Tiles at the right and bottom edges are smaller.
pub const TILE: u32 = 512;
const BYTES_PER_PIXEL: usize = 4;
/// Frames decoded or waiting: what the host leaves unacknowledged.
const QUEUE: usize = 2;
/// Largest surface kept in memory: 8K UHD, 127 MiB. Peers choose the size, and
/// a phone can't spare the 1 GiB that kr-session's per-side limit would allow.
const MAX_PIXELS: u64 = 7680 * 4320;

/// What the view needs to know before drawing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[repr(C)]
pub struct ScreenInfo {
    /// Remote surface in pixels; 0 before the first frame.
    pub width: u32,
    pub height: u32,
    /// Grows with every frame that changed anything.
    pub generation: u64,
    /// Remote pointer in surface pixels, or -1 when unknown or already drawn into the picture.
    pub cursor_x: i32,
    pub cursor_y: i32,
}

#[derive(Default)]
struct Surface {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    /// Generation in which each tile last changed, row by row.
    tiles: Vec<u64>,
    generation: u64,
    cursor: Option<(u32, u32)>,
}

impl Surface {
    fn resize(&mut self, width: u32, height: u32) {
        if (self.width, self.height) == (width, height) {
            return;
        }
        self.width = width;
        self.height = height;
        self.pixels.clear();
        self.pixels.resize(width as usize * height as usize * BYTES_PER_PIXEL, 0);
        self.tiles.clear();
        self.tiles.resize((width.div_ceil(TILE) * height.div_ceil(TILE)) as usize, self.generation);
    }

    /// Copy decoded `rgba` into `rect` and mark the tiles it touches.
    fn blit(&mut self, rect: &FrameRect, rgba: &[u8]) {
        let row = rect.w as usize * BYTES_PER_PIXEL;
        let stride = self.width as usize * BYTES_PER_PIXEL;
        for (line, src) in rgba.chunks_exact(row).take(rect.h as usize).enumerate() {
            let at = (rect.y as usize + line) * stride + rect.x as usize * BYTES_PER_PIXEL;
            self.pixels[at..at + row].copy_from_slice(src);
        }
        let columns = self.width.div_ceil(TILE);
        for ty in rect.y / TILE..=(rect.y + rect.h - 1) / TILE {
            for tx in rect.x / TILE..=(rect.x + rect.w - 1) / TILE {
                self.tiles[(ty * columns + tx) as usize] = self.generation;
            }
        }
    }
}

/// The remote screen of one session.
#[derive(Default)]
pub struct Screen {
    surface: Mutex<Surface>,
    closed: AtomicBool,
}

impl Screen {
    pub fn info(&self) -> ScreenInfo {
        let s = lock(&self.surface);
        let (cursor_x, cursor_y) = s.cursor.map_or((-1, -1), |(x, y)| (x as i32, y as i32));
        ScreenInfo { width: s.width, height: s.height, generation: s.generation, cursor_x, cursor_y }
    }

    /// Copy tile `index` into `out` as tightly packed RGBA rows when it is newer
    /// than `seen`. Returns the generation copied, or 0 when there is nothing
    /// new, `index` is out of range or `out` is too small.
    pub fn read_tile(&self, index: u32, seen: u64, out: &mut [u8]) -> u64 {
        let s = lock(&self.surface);
        let Some(&generation) = s.tiles.get(index as usize) else {
            return 0;
        };
        if generation <= seen {
            return 0;
        }
        let columns = s.width.div_ceil(TILE);
        let (x, y) = ((index % columns) * TILE, (index / columns) * TILE);
        let (w, h) = ((s.width - x).min(TILE) as usize, (s.height - y).min(TILE) as usize);
        let row = w * BYTES_PER_PIXEL;
        if out.len() < row * h {
            return 0;
        }
        let stride = s.width as usize * BYTES_PER_PIXEL;
        for (line, dst) in out.chunks_exact_mut(row).take(h).enumerate() {
            let at = (y as usize + line) * stride + x as usize * BYTES_PER_PIXEL;
            dst.copy_from_slice(&s.pixels[at..at + row]);
        }
        generation
    }

    /// Stop decoding; the session's sink detaches at its next frame.
    pub fn close(&self) {
        self.closed.store(true, Ordering::Relaxed);
    }

    fn draw(&self, frame: &VideoFrame) {
        if u64::from(frame.width) * u64::from(frame.height) > MAX_PIXELS {
            tracing::warn!(width = frame.width, height = frame.height, "remote screen too large; frame skipped");
            return;
        }
        // Decode before taking the lock, so the view never waits for a JPEG.
        let decoded: Vec<_> = frame
            .rects
            .iter()
            .filter_map(|rect| match decode(rect) {
                Ok(rgba) => Some((rect, rgba)),
                Err(e) => {
                    tracing::debug!(error = %e, "screen rectangle skipped");
                    None
                }
            })
            .collect();
        let mut s = lock(&self.surface);
        s.generation += 1;
        s.resize(frame.width, frame.height);
        for (rect, rgba) in &decoded {
            s.blit(rect, rgba);
        }
        s.cursor = if frame.cursor_in_frame { None } else { frame.cursor };
    }
}

/// Decode one rectangle to RGBA. The JPEG must have exactly the announced size,
/// which is checked from its header before the pixels are allocated.
fn decode(rect: &FrameRect) -> Result<Vec<u8>, String> {
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .set_max_width(rect.w as usize)
        .set_max_height(rect.h as usize);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(rect.data.as_slice()), options);
    decoder.decode_headers().map_err(|e| format!("{e:?}"))?;
    let size = decoder.dimensions().ok_or("no dimensions")?;
    if size != (rect.w as usize, rect.h as usize) {
        return Err(format!("JPEG is {}x{}, announced {}x{}", size.0, size.1, rect.w, rect.h));
    }
    let rgba = decoder.decode().map_err(|e| format!("{e:?}"))?;
    if rgba.len() != rect.w as usize * rect.h as usize * BYTES_PER_PIXEL {
        return Err("unexpected pixel format".into());
    }
    Ok(rgba)
}

/// A screen and the sink that feeds it.
pub fn screen() -> std::io::Result<(Arc<Screen>, VideoSink)> {
    let screen = Arc::new(Screen::default());
    let (tx, rx): (SyncSender<VideoFrame>, Receiver<VideoFrame>) = sync_channel(QUEUE);
    let drawn = screen.clone();
    std::thread::Builder::new().name("kr-video".into()).spawn(move || {
        while let Ok(frame) = rx.recv() {
            if drawn.closed.load(Ordering::Relaxed) {
                break;
            }
            drawn.draw(&frame);
        }
    })?;
    let fed = screen.clone();
    let sink: VideoSink = Arc::new(move |frame: &VideoFrame| {
        if fed.closed.load(Ordering::Relaxed) {
            return false;
        }
        // Waits while the decoder is `QUEUE` frames behind (see the module docs).
        tokio::task::block_in_place(|| tx.send(frame.clone()).is_ok())
    });
    Ok((screen, sink))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kr_session::VideoCodec;

    /// A flat-coloured JPEG rectangle.
    pub fn rect(x: u32, y: u32, w: u32, h: u32, rgb: [u8; 3]) -> FrameRect {
        let pixels: Vec<u8> = rgb.iter().copied().cycle().take((w * h * 3) as usize).collect();
        let mut data = Vec::new();
        jpeg_encoder::Encoder::new(&mut data, 100)
            .encode(&pixels, w as u16, h as u16, jpeg_encoder::ColorType::Rgb)
            .unwrap();
        FrameRect { x, y, w, h, data }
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
            cursor: Some((3, 4)),
            cursor_in_frame: false,
        }
    }

    fn near(pixel: &[u8], rgb: [u8; 3]) -> bool {
        pixel[..3].iter().zip(rgb).all(|(a, b)| a.abs_diff(b) <= 4) && pixel[3] == 255
    }

    #[test]
    fn draws_and_reports_only_changed_tiles() {
        let screen = Screen::default();
        assert_eq!(screen.info().width, 0);
        // 3 x 2 tiles, the last column 76 and the last row 88 pixels.
        screen.draw(&frame(1100, 600, vec![rect(0, 0, 1100, 600, [200, 30, 30])]));
        let info = screen.info();
        assert_eq!((info.width, info.height, info.cursor_x, info.cursor_y), (1100, 600, 3, 4));
        let mut out = vec![0; (TILE * TILE * 4) as usize];
        for tile in 0..6 {
            assert_eq!(screen.read_tile(tile, 0, &mut out), info.generation, "tile {tile}");
        }
        assert!(near(&out[..4], [200, 30, 30]), "the corner tile holds {:?}", &out[..4]);
        assert_eq!(screen.read_tile(6, 0, &mut out), 0, "out of range");

        screen.draw(&frame(1100, 600, vec![rect(1030, 520, 16, 16, [10, 180, 40])]));
        let changed: Vec<u32> = (0..6).filter(|t| screen.read_tile(*t, info.generation, &mut out) != 0).collect();
        assert_eq!(changed, [5]);
        // Row 8, column 6 of the 76-pixel-wide corner tile is the patch's first pixel.
        let at = (8 * 76 + 6) * 4;
        assert!(near(&out[at..at + 4], [10, 180, 40]), "{:?}", &out[at..at + 4]);
        assert!(near(&out[..4], [200, 30, 30]));
    }

    #[test]
    fn refuses_small_buffers_and_lying_rectangles() {
        let screen = Screen::default();
        screen.draw(&frame(64, 64, vec![rect(0, 0, 64, 64, [0, 0, 200])]));
        let seen = screen.info().generation;
        assert_eq!(screen.read_tile(0, 0, &mut [0; 64 * 64 * 4 - 1]), 0);

        // Announced 32x32, but the JPEG is 64x64; and one that isn't a JPEG.
        let lying = FrameRect { w: 32, h: 32, ..rect(0, 0, 64, 64, [0, 200, 0]) };
        let junk = FrameRect { x: 0, y: 0, w: 8, h: 8, data: vec![0xFF, 0xD8, 0xFF, 1, 2] };
        screen.draw(&frame(64, 64, vec![lying, junk]));
        assert_eq!(screen.read_tile(0, seen, &mut [0; 64 * 64 * 4]), 0, "nothing was drawn");
    }

    #[test]
    fn a_new_size_redraws_everything_and_huge_ones_are_skipped() {
        let screen = Screen::default();
        screen.draw(&frame(64, 64, vec![rect(0, 0, 64, 64, [9, 9, 9])]));
        let seen = screen.info().generation;
        screen.draw(&frame(128, 32, vec![rect(0, 0, 128, 32, [9, 9, 9])]));
        assert_eq!((screen.info().width, screen.info().height), (128, 32));
        assert!(screen.read_tile(0, seen, &mut [0; 128 * 32 * 4]) > seen);
        screen.draw(&frame(16_384, 16_384, vec![]));
        assert_eq!(screen.info().width, 128);
    }

    #[test]
    fn the_cursor_is_hidden_when_the_picture_has_it() {
        let screen = Screen::default();
        let mut f = frame(64, 64, vec![]);
        f.cursor_in_frame = true;
        screen.draw(&f);
        assert_eq!((screen.info().cursor_x, screen.info().cursor_y), (-1, -1));
    }
}
