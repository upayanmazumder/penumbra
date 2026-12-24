//! Conversions between sRGB and OKLab.

use penumbra_core::Rgb;

/// A color in OKLab.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Lab {
    pub(crate) l: f32,
    pub(crate) a: f32,
    pub(crate) b: f32,
}

/// A color in the polar form of OKLab. The hue is in radians.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Lch {
    pub(crate) l: f32,
    pub(crate) c: f32,
    pub(crate) h: f32,
}

impl Lab {
    pub(crate) fn chroma(self) -> f32 {
        self.a.hypot(self.b)
    }

    pub(crate) fn distance(self, other: Lab) -> f32 {
        ((self.l - other.l).powi(2) + (self.a - other.a).powi(2) + (self.b - other.b).powi(2))
            .sqrt()
    }

    pub(crate) fn to_lch(self) -> Lch {
        Lch {
            l: self.l,
            c: self.chroma(),
            h: self.b.atan2(self.a),
        }
    }

    pub(crate) fn from_rgb(rgb: Rgb) -> Self {
        linear_to_lab(rgb.to_linear())
    }
}

impl Lch {
    pub(crate) fn to_lab(self) -> Lab {
        Lab {
            l: self.l,
            a: self.c * self.h.cos(),
            b: self.c * self.h.sin(),
        }
    }

    /// Converts to sRGB. It lowers the chroma at the same lightness and hue
    /// until the color fits the sRGB gamut.
    pub(crate) fn to_rgb_clipped(self) -> Rgb {
        let fits = |c: f32| in_gamut(lab_to_linear(Lch { c, ..self }.to_lab()));
        let mut chroma = self.c.max(0.0);
        if !fits(chroma) {
            let (mut low, mut high) = (0.0_f32, chroma);
            for _ in 0..24 {
                let mid = (low + high) / 2.0;
                if fits(mid) {
                    low = mid;
                } else {
                    high = mid;
                }
            }
            chroma = low;
        }
        let [r, g, b] = lab_to_linear(Lch { c: chroma, ..self }.to_lab());
        Rgb::new(encode(r), encode(g), encode(b))
    }
}

const GAMUT_EPSILON: f32 = 1e-4;

fn in_gamut(linear: [f32; 3]) -> bool {
    linear
        .iter()
        .all(|c| (-GAMUT_EPSILON..=1.0 + GAMUT_EPSILON).contains(c))
}

pub(crate) fn linear_to_lab([r, g, b]: [f32; 3]) -> Lab {
    let l = 0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b;
    let m = 0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b;
    let s = 0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b;
    let (l, m, s) = (l.cbrt(), m.cbrt(), s.cbrt());
    Lab {
        l: 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        a: 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        b: 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    }
}

pub(crate) fn lab_to_linear(lab: Lab) -> [f32; 3] {
    let l = lab.l + 0.396_337_78 * lab.a + 0.215_803_76 * lab.b;
    let m = lab.l - 0.105_561_346 * lab.a - 0.063_854_17 * lab.b;
    let s = lab.l - 0.089_484_18 * lab.a - 1.291_485_5 * lab.b;
    let (l, m, s) = (l.powi(3), m.powi(3), s.powi(3));
    [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ]
}

fn encode(linear: f32) -> u8 {
    let c = linear.clamp(0.0, 1.0);
    let srgb = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (srgb * 255.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rstest::rstest;

    #[rstest]
    #[case(Rgb::new(0, 0, 0), 0.0)]
    #[case(Rgb::new(255, 255, 255), 1.0)]
    fn gray_endpoints(#[case] rgb: Rgb, #[case] l: f32) {
        let lab = Lab::from_rgb(rgb);
        assert!((lab.l - l).abs() < 1e-3, "got {lab:?}");
        assert!(lab.chroma() < 1e-3, "got {lab:?}");
    }

    #[test]
    fn red_matches_reference() {
        let lab = Lab::from_rgb(Rgb::new(255, 0, 0));
        assert!((lab.l - 0.627_955).abs() < 1e-3, "got {lab:?}");
        assert!((lab.a - 0.224_863).abs() < 1e-3, "got {lab:?}");
        assert!((lab.b - 0.125_846).abs() < 1e-3, "got {lab:?}");
    }

    #[test]
    fn clipping_keeps_out_of_gamut_colors_valid() {
        let lch = Lch {
            l: 0.85,
            c: 0.4,
            h: 4.6,
        };
        let back = Lab::from_rgb(lch.to_rgb_clipped());
        assert!((back.l - 0.85).abs() < 0.01, "got {back:?}");
        assert!(back.chroma() < 0.4);
    }

    proptest! {
        #[test]
        fn rgb_round_trip(r: u8, g: u8, b: u8) {
            let rgb = Rgb::new(r, g, b);
            prop_assert_eq!(Lab::from_rgb(rgb).to_lch().to_rgb_clipped(), rgb);
        }

        #[test]
        fn clipping_keeps_lightness(l in 0.45_f32..=0.85, c in 0.0_f32..0.5, h in -3.2_f32..3.2) {
            let back = Lab::from_rgb(Lch { l, c, h }.to_rgb_clipped());
            prop_assert!((back.l - l).abs() < 0.01, "wanted {l}, got {back:?}");
        }
    }
}
