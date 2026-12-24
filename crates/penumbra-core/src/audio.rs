//! Audio analysis frames.

/// The number of spectrum bands, low to high.
pub const SPECTRUM_BANDS: usize = 32;

/// One analysis frame. Every value is in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AudioFrame {
    pub level: f32,
    pub beat: f32,
    pub spectrum: [f32; SPECTRUM_BANDS],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_silent() {
        let frame = AudioFrame::default();
        assert_eq!(frame.level, 0.0);
        assert_eq!(frame.beat, 0.0);
        assert!(frame.spectrum.iter().all(|&band| band == 0.0));
        assert_eq!(frame.spectrum.len(), 32);
    }
}
