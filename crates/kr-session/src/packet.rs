//! ARCHITECTURE §5.3 video packet (the `attach_video` channel format).
//!
//! ```text
//! offset size  field
//! 0      1     magic = 0x4B ('K')
//! 1      1     version = 1
//! 2      1     codec: 1 = JPEG rects, 2 = H.264 Annex-B (reserved)
//! 3      1     flags: bit0 = keyframe, bit1 = cursor drawn into the pixels
//! 4      4     seq (u32, low bits of VideoFrame.seq)
//! 8      4     width
//! 12     4     height
//! 16     4     display index
//! 20     2     rectCount
//! 22     2     reserved (0)
//! 24     4     cursorX (i32, -1 = unknown)
//! 28     4     cursorY (i32, -1 = unknown)
//! 32     8     capturedMs (f64)
//! 40     ...   rectCount × { x u32, y u32, w u32, h u32, len u32, data[len] }
//! ```
//! All integers little-endian.

use kr_proto::session::{VideoCodec, VideoFrame};

/// First byte of every packet (`'K'`).
pub const PACKET_MAGIC: u8 = 0x4B;
/// Packet format version.
pub const PACKET_VERSION: u8 = 1;
/// Size of the fixed header before the rects.
pub const PACKET_HEADER_LEN: usize = 40;
const RECT_HEADER_LEN: usize = 20;

const FLAG_KEYFRAME: u8 = 0b01;
const FLAG_CURSOR_IN_FRAME: u8 = 0b10;

fn codec_byte(codec: VideoCodec) -> u8 {
    match codec {
        VideoCodec::Jpeg => 1,
        VideoCodec::H264 => 2,
    }
}

fn cursor_coord(v: u32) -> i32 {
    i32::try_from(v).unwrap_or(i32::MAX)
}

pub(crate) fn encode(frame: &VideoFrame) -> Vec<u8> {
    // rectCount is a u16; real frames carry ≤ 16 rects, anything beyond is dropped.
    let rects = &frame.rects[..frame.rects.len().min(usize::from(u16::MAX))];
    let body: usize = rects.iter().map(|r| RECT_HEADER_LEN + r.data.len()).sum();
    let mut out = Vec::with_capacity(PACKET_HEADER_LEN + body);

    let mut flags = 0u8;
    if frame.keyframe {
        flags |= FLAG_KEYFRAME;
    }
    if frame.cursor_in_frame {
        flags |= FLAG_CURSOR_IN_FRAME;
    }
    let (cx, cy) = match frame.cursor {
        Some((x, y)) => (cursor_coord(x), cursor_coord(y)),
        None => (-1, -1),
    };

    out.push(PACKET_MAGIC);
    out.push(PACKET_VERSION);
    out.push(codec_byte(frame.codec));
    out.push(flags);
    out.extend_from_slice(&(frame.seq as u32).to_le_bytes()); // low 32 bits by contract
    out.extend_from_slice(&frame.width.to_le_bytes());
    out.extend_from_slice(&frame.height.to_le_bytes());
    out.extend_from_slice(&frame.display.to_le_bytes());
    out.extend_from_slice(&(rects.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&cx.to_le_bytes());
    out.extend_from_slice(&cy.to_le_bytes());
    out.extend_from_slice(&(frame.captured_ms as f64).to_le_bytes());
    debug_assert_eq!(out.len(), PACKET_HEADER_LEN);

    for r in rects {
        // A single rect can't exceed the 64 MiB session message limit, so its length fits a u32.
        let len = u32::try_from(r.data.len()).unwrap_or(u32::MAX);
        out.extend_from_slice(&r.x.to_le_bytes());
        out.extend_from_slice(&r.y.to_le_bytes());
        out.extend_from_slice(&r.w.to_le_bytes());
        out.extend_from_slice(&r.h.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&r.data[..len as usize]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use kr_proto::session::FrameRect;

    fn u16_at(b: &[u8], o: usize) -> u16 {
        u16::from_le_bytes([b[o], b[o + 1]])
    }
    fn u32_at(b: &[u8], o: usize) -> u32 {
        u32::from_le_bytes(b[o..o + 4].try_into().unwrap())
    }
    fn i32_at(b: &[u8], o: usize) -> i32 {
        i32::from_le_bytes(b[o..o + 4].try_into().unwrap())
    }
    fn f64_at(b: &[u8], o: usize) -> f64 {
        f64::from_le_bytes(b[o..o + 8].try_into().unwrap())
    }

    fn frame() -> VideoFrame {
        VideoFrame {
            seq: 0x1_2345_6789, // > u32: only the low 32 bits are sent
            display: 3,
            width: 1920,
            height: 1080,
            codec: VideoCodec::Jpeg,
            keyframe: true,
            captured_ms: 1_733_800_000_123,
            rects: vec![
                FrameRect { x: 0, y: 64, w: 128, h: 32, data: vec![0xFF, 0xD8, 0xFF, 0xD9] },
                FrameRect { x: 640, y: 0, w: 64, h: 64, data: vec![7; 3] },
            ],
            cursor: Some((100, 200)),
            cursor_in_frame: true,
        }
    }

    #[test]
    fn header_offsets_match_spec() {
        let f = frame();
        let p = encode(&f);
        assert_eq!(p[0], 0x4B, "magic");
        assert_eq!(p[1], 1, "version");
        assert_eq!(p[2], 1, "codec JPEG");
        assert_eq!(p[3], 0b11, "flags keyframe + cursor_in_frame");
        assert_eq!(u32_at(&p, 4), 0x2345_6789, "seq low bits");
        assert_eq!(u32_at(&p, 8), 1920, "width");
        assert_eq!(u32_at(&p, 12), 1080, "height");
        assert_eq!(u32_at(&p, 16), 3, "display");
        assert_eq!(u16_at(&p, 20), 2, "rectCount");
        assert_eq!(u16_at(&p, 22), 0, "reserved");
        assert_eq!(i32_at(&p, 24), 100, "cursorX");
        assert_eq!(i32_at(&p, 28), 200, "cursorY");
        assert_eq!(f64_at(&p, 32), 1_733_800_000_123.0, "capturedMs");

        // rect 0 at 40
        let o = PACKET_HEADER_LEN;
        assert_eq!((u32_at(&p, o), u32_at(&p, o + 4), u32_at(&p, o + 8), u32_at(&p, o + 12)), (0, 64, 128, 32));
        assert_eq!(u32_at(&p, o + 16), 4);
        assert_eq!(&p[o + 20..o + 24], &[0xFF, 0xD8, 0xFF, 0xD9]);
        // rect 1 right after
        let o = o + 24;
        assert_eq!((u32_at(&p, o), u32_at(&p, o + 4), u32_at(&p, o + 8), u32_at(&p, o + 12)), (640, 0, 64, 64));
        assert_eq!(u32_at(&p, o + 16), 3);
        assert_eq!(&p[o + 20..], &[7, 7, 7]);
        assert_eq!(p.len(), 40 + 24 + 23);
    }

    #[test]
    fn flags_cursor_and_codec_variants() {
        let mut f = frame();
        f.keyframe = false;
        f.cursor_in_frame = false;
        f.cursor = None;
        f.codec = VideoCodec::H264;
        f.rects.clear();
        let p = encode(&f);
        assert_eq!(p.len(), PACKET_HEADER_LEN);
        assert_eq!(p[2], 2, "codec H.264");
        assert_eq!(p[3], 0, "no flags");
        assert_eq!(i32_at(&p, 24), -1, "cursorX unknown");
        assert_eq!(i32_at(&p, 28), -1, "cursorY unknown");
        assert_eq!(u16_at(&p, 20), 0);

        f.keyframe = true;
        assert_eq!(encode(&f)[3], 0b01);
        f.keyframe = false;
        f.cursor_in_frame = true;
        assert_eq!(encode(&f)[3], 0b10);
    }
}
