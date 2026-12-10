//! Quality presets (§4.3 of the architecture doc).

use kr_proto::session::Quality;

/// Encoding parameters for one [`Quality`] level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct QualityPreset {
    /// Maximum output width in pixels (`None` = native resolution).
    pub max_width: Option<u32>,
    /// JPEG quality 1..=100.
    pub jpeg_quality: u8,
    /// Frame rate cap.
    pub fps: u32,
    /// Encode chroma at full resolution (4:4:4) instead of 4:2:0. Sharper
    /// coloured text, ~1.5× bytes and encode time.
    pub chroma_444: bool,
}

impl QualityPreset {
    /// The preset for a quality level.
    pub const fn for_quality(q: Quality) -> Self {
        match q {
            Quality::Speed => Self { max_width: Some(1280), jpeg_quality: 50, fps: 30, chroma_444: false },
            Quality::Balanced => Self { max_width: Some(1920), jpeg_quality: 70, fps: 30, chroma_444: false },
            Quality::Best => Self { max_width: None, jpeg_quality: 85, fps: 20, chroma_444: true },
        }
    }

    /// Output surface size for a captured `src_w × src_h` frame (aspect preserved,
    /// never upscaled, never zero).
    pub fn output_size(&self, src_w: u32, src_h: u32) -> (u32, u32) {
        match self.max_width {
            Some(max) if src_w > max && max > 0 => {
                let h = ((src_h as u64 * max as u64 + src_w as u64 / 2) / src_w as u64).max(1) as u32;
                (max, h)
            }
            _ => (src_w.max(1), src_h.max(1)),
        }
    }

    /// Effective frame rate given the caller's cap (`0` = no extra cap).
    pub fn effective_fps(&self, max_fps: u32) -> u32 {
        if max_fps == 0 { self.fps } else { self.fps.min(max_fps).max(1) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_match_spec() {
        let s = QualityPreset::for_quality(Quality::Speed);
        assert_eq!((s.max_width, s.jpeg_quality, s.fps), (Some(1280), 50, 30));
        let b = QualityPreset::for_quality(Quality::Balanced);
        assert_eq!((b.max_width, b.jpeg_quality, b.fps), (Some(1920), 70, 30));
        let n = QualityPreset::for_quality(Quality::Best);
        assert_eq!((n.max_width, n.jpeg_quality, n.fps), (None, 85, 20));
    }

    #[test]
    fn output_size_downscales_only() {
        let s = QualityPreset::for_quality(Quality::Speed);
        assert_eq!(s.output_size(3024, 1964), (1280, 831));
        assert_eq!(s.output_size(1920, 1080), (1280, 720));
        assert_eq!(s.output_size(1024, 768), (1024, 768));
        let b = QualityPreset::for_quality(Quality::Balanced);
        assert_eq!(b.output_size(3840, 2160), (1920, 1080));
        assert_eq!(b.output_size(1920, 1080), (1920, 1080));
        let n = QualityPreset::for_quality(Quality::Best);
        assert_eq!(n.output_size(3024, 1964), (3024, 1964));
        assert_eq!(n.output_size(0, 0), (1, 1));
    }

    #[test]
    fn fps_cap() {
        let s = QualityPreset::for_quality(Quality::Speed);
        assert_eq!(s.effective_fps(0), 30);
        assert_eq!(s.effective_fps(10), 10);
        assert_eq!(s.effective_fps(60), 30);
    }
}
