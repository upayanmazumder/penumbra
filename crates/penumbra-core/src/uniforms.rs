//! The GPU uniform block. See `docs/spec/effects.md`.

use bytemuck::{Pod, Zeroable};

/// The `Penumbra` uniform block at `@group(0) @binding(0)`.
///
/// The layout is std140-compatible and 240 bytes. The field order matches the WGSL struct.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Default, Pod, Zeroable)]
pub struct EffectUniforms {
    /// Output size in physical px.
    pub resolution: [f32; 2],
    /// The top-left of this strip in output px.
    pub origin: [f32; 2],
    /// Seconds since daemon start.
    pub time: f32,
    /// `0..1` after motion mapping.
    pub beat: f32,
    /// `0..1`.
    pub level: f32,
    /// `0..1` fade.
    pub opacity: f32,
    pub thickness: f32,
    pub spread: f32,
    pub corner_radius: f32,
    pub brightness: f32,
    /// Linear RGB, `a = 1`.
    pub color_a: [f32; 4],
    /// Linear RGB, `a = 1`.
    pub color_b: [f32; 4],
    /// Linear RGB times intensity, `a = intensity`.
    pub flash: [f32; 4],
    /// `x` = gradient (0 solid, 1 gradient), `y` = gradient speed, `z` and `w` are 0.
    pub params: [f32; 4],
    /// 32 bands, low to high.
    pub spectrum: [[f32; 4]; 8],
}

impl EffectUniforms {
    /// Returns the block as bytes for a GPU buffer write.
    pub fn as_bytes(&self) -> &[u8] {
        bytemuck::bytes_of(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{align_of, offset_of, size_of};

    #[test]
    fn size_is_240() {
        assert_eq!(size_of::<EffectUniforms>(), 240);
        assert_eq!(align_of::<EffectUniforms>(), 4);
    }

    #[test]
    fn offsets_match_std140() {
        assert_eq!(offset_of!(EffectUniforms, resolution), 0);
        assert_eq!(offset_of!(EffectUniforms, origin), 8);
        assert_eq!(offset_of!(EffectUniforms, time), 16);
        assert_eq!(offset_of!(EffectUniforms, brightness), 44);
        assert_eq!(offset_of!(EffectUniforms, color_a), 48);
        assert_eq!(offset_of!(EffectUniforms, color_b), 64);
        assert_eq!(offset_of!(EffectUniforms, flash), 80);
        assert_eq!(offset_of!(EffectUniforms, params), 96);
        assert_eq!(offset_of!(EffectUniforms, spectrum), 112);
    }

    #[test]
    fn default_is_zeroed() {
        assert_eq!(EffectUniforms::default(), EffectUniforms::zeroed());
        assert!(EffectUniforms::default().as_bytes().iter().all(|&b| b == 0));
        assert_eq!(EffectUniforms::default().as_bytes().len(), 240);
    }
}
