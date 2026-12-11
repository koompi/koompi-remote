//! Defences against a hostile peer: string sanitising, size caps, frame
//! validation and rate limits. Everything the peer controls passes through
//! here before it reaches the snapshot, an event or a backend.

use std::time::{Duration, Instant};

use crate::{DisplayInfo, MAX_CHAT_CHARS, PeerInfo, VideoCodec, VideoFrame};

/// Peer name / OS / app version / display name length cap (chars).
pub(crate) const MAX_LABEL_CHARS: usize = 64;
/// Displays kept from a host's `DisplayList`.
pub(crate) const MAX_DISPLAYS: usize = 16;
/// Receive limit until the peer is authorised (`set_max_message_len`).
pub(crate) const PRE_AUTH_MAX_MSG: usize = 64 * 1024;

/// Frame validation limits (viewer).
pub(crate) const MAX_FRAME_DIM: u32 = 16_384;
pub(crate) const MAX_FRAME_RECTS: usize = 256;
pub(crate) const MAX_RECT_BYTES: usize = 8 * 1024 * 1024;
/// Consecutive invalid frames before the viewer gives up with `ProtocolError`.
pub(crate) const MAX_BAD_FRAMES: u32 = 10;

/// Truncate to at most `max` chars (on a char boundary).
pub(crate) fn cap_chars(mut s: String, max: usize) -> String {
    if let Some((i, _)) = s.char_indices().nth(max) {
        s.truncate(i);
    }
    s
}

/// Chat text in either direction.
pub(crate) fn cap_chat(text: String) -> String {
    cap_chars(text, MAX_CHAT_CHARS)
}

/// Bidi controls and other invisible format characters that can make a name
/// render as something else (U+202A–U+202E, U+2066–U+2069, LRM/RLM, ALM).
pub(crate) fn is_spoofing_char(c: char) -> bool {
    matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{200E}' | '\u{200F}' | '\u{061C}')
}

/// A short single-line label from the peer: control and bidi/format
/// characters removed, trimmed, at most [`MAX_LABEL_CHARS`] chars.
pub(crate) fn sanitize_label(s: &str) -> String {
    let cleaned: String = s.chars().filter(|&c| !c.is_control() && !is_spoofing_char(c)).collect();
    cap_chars(cleaned.trim().to_string(), MAX_LABEL_CHARS).trim_end().to_string()
}

pub(crate) fn sanitize_peer(info: PeerInfo) -> PeerInfo {
    PeerInfo {
        display_name: sanitize_label(&info.display_name),
        os: sanitize_label(&info.os),
        app_version: sanitize_label(&info.app_version),
    }
}

/// A host's display list: at most [`MAX_DISPLAYS`], names sanitised; the
/// active index is clamped into the list.
pub(crate) fn sanitize_displays(mut displays: Vec<DisplayInfo>, active: u32) -> (Vec<DisplayInfo>, u32) {
    displays.truncate(MAX_DISPLAYS);
    for d in &mut displays {
        d.name = sanitize_label(&d.name);
    }
    let active = if (active as usize) < displays.len() { active } else { 0 };
    (displays, active)
}

/// Why a frame was refused (for logs).
pub(crate) fn validate_frame(f: &VideoFrame) -> Result<(), &'static str> {
    if f.codec != VideoCodec::Jpeg {
        return Err("unsupported codec");
    }
    if !(1..=MAX_FRAME_DIM).contains(&f.width) || !(1..=MAX_FRAME_DIM).contains(&f.height) {
        return Err("frame size out of range");
    }
    if f.rects.len() > MAX_FRAME_RECTS {
        return Err("too many rects");
    }
    let frame_area = u64::from(f.width) * u64::from(f.height);
    let mut area = 0u64;
    for r in &f.rects {
        if r.w == 0 || r.h == 0 {
            return Err("empty rect");
        }
        let inside = r.x.checked_add(r.w).is_some_and(|right| right <= f.width)
            && r.y.checked_add(r.h).is_some_and(|bottom| bottom <= f.height);
        if !inside {
            return Err("rect outside the frame");
        }
        if r.data.len() > MAX_RECT_BYTES {
            return Err("rect data too large");
        }
        area += u64::from(r.w) * u64::from(r.h);
    }
    if area > 2 * frame_area {
        return Err("rects cover more than twice the frame");
    }
    Ok(())
}

/// Fixed-window rate limit: at most `max` events per `per`.
pub(crate) struct RateLimit {
    max: u32,
    per: Duration,
    window: Instant,
    count: u32,
}

impl RateLimit {
    pub fn new(max: u32, per: Duration) -> Self {
        Self { max, per, window: Instant::now(), count: 0 }
    }

    /// `true` if one more event fits (and counts it).
    pub fn allow(&mut self) -> bool {
        if self.window.elapsed() >= self.per {
            self.window = Instant::now();
            self.count = 0;
        }
        if self.count < self.max {
            self.count += 1;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FrameRect;

    #[test]
    fn caps_on_char_boundary() {
        assert_eq!(cap_chars("héllo".into(), 2), "hé");
        assert_eq!(cap_chars("hi".into(), 5), "hi");
        assert_eq!(cap_chat("ក".repeat(5000)).chars().count(), MAX_CHAT_CHARS);
    }

    #[test]
    fn labels_lose_controls_and_bidi() {
        assert_eq!(sanitize_label("  Alice\n\u{0007}PC\t "), "AlicePC");
        // "evil\u{202E}fdp.exe" would render as "evilexe.pdf".
        assert_eq!(sanitize_label("evil\u{202E}fdp.exe"), "evilfdp.exe");
        let all_bidi = "\u{202A}\u{202B}\u{202C}\u{202D}\u{202E}\u{2066}\u{2067}\u{2068}\u{2069}\u{200E}\u{200F}\u{061C}";
        assert_eq!(sanitize_label(&format!("a{all_bidi}b")), "ab");
        assert_eq!(sanitize_label("កុំព្យូទ័រ"), "កុំព្យូទ័រ"); // Khmer survives
        assert_eq!(sanitize_label(&"x".repeat(500)).chars().count(), MAX_LABEL_CHARS);
        assert_eq!(sanitize_label(&format!("{} y", "x".repeat(63))), "x".repeat(63));
    }

    #[test]
    fn display_lists_are_bounded() {
        let d = |i: u32| DisplayInfo {
            index: i,
            name: format!("Display\u{202E}{i}\n"),
            width: 100,
            height: 100,
            scale_milli: 1000,
            primary: i == 0,
        };
        let (list, active) = sanitize_displays((0..40).map(d).collect(), 30);
        assert_eq!(list.len(), MAX_DISPLAYS);
        assert_eq!(active, 0);
        assert_eq!(list[3].name, "Display3");
        let (_, active) = sanitize_displays((0..3).map(d).collect(), 2);
        assert_eq!(active, 2);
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

    fn rect(x: u32, y: u32, w: u32, h: u32) -> FrameRect {
        FrameRect { x, y, w, h, data: vec![0; 4] }
    }

    #[test]
    fn frame_validation() {
        assert!(validate_frame(&frame(100, 50, vec![rect(0, 0, 100, 50)])).is_ok());
        assert!(validate_frame(&frame(100, 50, vec![])).is_ok());
        assert!(validate_frame(&frame(0, 50, vec![])).is_err());
        assert!(validate_frame(&frame(16_385, 50, vec![])).is_err());
        assert!(validate_frame(&frame(100, 50, vec![rect(90, 0, 11, 10)])).is_err());
        assert!(validate_frame(&frame(100, 50, vec![rect(u32::MAX, 0, 2, 10)])).is_err());
        assert!(validate_frame(&frame(100, 50, vec![rect(0, 0, 0, 10)])).is_err());
        assert!(validate_frame(&frame(10, 10, vec![rect(0, 0, 1, 1); 257])).is_err());
        assert!(validate_frame(&frame(10, 10, vec![rect(0, 0, 10, 10); 2])).is_ok());
        assert!(validate_frame(&frame(10, 10, vec![rect(0, 0, 10, 10); 3])).is_err());
        let mut big = rect(0, 0, 10, 10);
        big.data = vec![0; MAX_RECT_BYTES + 1];
        assert!(validate_frame(&frame(10, 10, vec![big])).is_err());
        let mut h264 = frame(10, 10, vec![]);
        h264.codec = VideoCodec::H264;
        assert!(validate_frame(&h264).is_err());
    }

    #[test]
    fn rate_limit_window() {
        let mut r = RateLimit::new(4, Duration::from_millis(50));
        assert!((0..4).all(|_| r.allow()));
        assert!(!r.allow());
        std::thread::sleep(Duration::from_millis(60));
        assert!(r.allow());
    }
}
