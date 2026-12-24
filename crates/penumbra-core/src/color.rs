//! sRGB colors and the two-color palette.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// An error from parsing a color.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ColorError {
    /// The text is not `#rrggbb` or `#rgb`.
    #[error("invalid color {0:?}: use #rrggbb or #rgb")]
    Invalid(String),
}

/// An 8-bit sRGB color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// Makes a color from its three channels.
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// Converts the color to linear RGB in `0.0..=1.0` with the sRGB EOTF.
    pub fn to_linear(self) -> [f32; 3] {
        [
            srgb_to_linear(self.r),
            srgb_to_linear(self.g),
            srgb_to_linear(self.b),
        ]
    }
}

fn srgb_to_linear(channel: u8) -> f32 {
    let c = f32::from(channel) / 255.0;
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn hex_digit(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

impl FromStr for Rgb {
    type Err = ColorError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let invalid = || ColorError::Invalid(s.to_owned());
        let digits = s.strip_prefix('#').ok_or_else(invalid)?.as_bytes();
        let values = digits
            .iter()
            .map(|&byte| hex_digit(byte))
            .collect::<Option<Vec<u8>>>()
            .ok_or_else(invalid)?;
        match values.as_slice() {
            [r, g, b] => Ok(Self::new(r * 17, g * 17, b * 17)),
            [r1, r2, g1, g2, b1, b2] => Ok(Self::new(r1 * 16 + r2, g1 * 16 + g2, b1 * 16 + b2)),
            _ => Err(invalid()),
        }
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        text.parse().map_err(serde::de::Error::custom)
    }
}

/// The two colors of the glow.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(from = "[Rgb; 2]", into = "[Rgb; 2]")]
pub struct Palette {
    pub primary: Rgb,
    pub secondary: Rgb,
}

impl Palette {
    /// Makes a palette from two colors.
    pub const fn new(primary: Rgb, secondary: Rgb) -> Self {
        Self { primary, secondary }
    }
}

impl From<[Rgb; 2]> for Palette {
    fn from([primary, secondary]: [Rgb; 2]) -> Self {
        Self { primary, secondary }
    }
}

impl From<Palette> for [Rgb; 2] {
    fn from(palette: Palette) -> Self {
        [palette.primary, palette.secondary]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use rstest::rstest;

    #[rstest]
    #[case("#ABC", Rgb::new(0xaa, 0xbb, 0xcc))]
    #[case("#abc", Rgb::new(0xaa, 0xbb, 0xcc))]
    #[case("#112233", Rgb::new(0x11, 0x22, 0x33))]
    #[case("#FfA0c9", Rgb::new(0xff, 0xa0, 0xc9))]
    #[case("#000", Rgb::new(0, 0, 0))]
    fn parses_valid_colors(#[case] input: &str, #[case] expected: Rgb) {
        assert_eq!(input.parse::<Rgb>(), Ok(expected));
    }

    #[test]
    fn short_form_displays_long_form() {
        let color: Rgb = "#ABC".parse().unwrap();
        assert_eq!(color.to_string(), "#aabbcc");
    }

    #[rstest]
    #[case("")]
    #[case("#12345")]
    #[case("red")]
    #[case("#")]
    #[case("112233")]
    #[case("#1122334")]
    #[case("#gg0000")]
    #[case("#+12345")]
    #[case("#１２３")]
    fn rejects_invalid_colors(#[case] input: &str) {
        assert_eq!(
            input.parse::<Rgb>(),
            Err(ColorError::Invalid(input.to_owned()))
        );
    }

    #[test]
    fn linear_endpoints() {
        assert_eq!(Rgb::new(0, 0, 0).to_linear(), [0.0, 0.0, 0.0]);
        assert_eq!(Rgb::new(255, 255, 255).to_linear(), [1.0, 1.0, 1.0]);
    }

    #[test]
    fn linear_mid_gray() {
        let [r, _, _] = Rgb::new(128, 128, 128).to_linear();
        assert!((r - 0.215_861).abs() < 1e-5, "got {r}");
    }

    #[test]
    fn palette_serializes_as_array() {
        let palette = Palette::new(Rgb::new(0x11, 0x22, 0x33), Rgb::new(0x44, 0x55, 0x66));
        let json = serde_json::to_string(&palette).unwrap();
        assert_eq!(json, r##"["#112233","#445566"]"##);
        let back: Palette = serde_json::from_str(&json).unwrap();
        assert_eq!(back, palette);
    }

    #[test]
    fn palette_rejects_bad_color() {
        assert!(serde_json::from_str::<Palette>(r##"["#112233","red"]"##).is_err());
    }

    proptest! {
        #[test]
        fn display_parse_round_trip(r: u8, g: u8, b: u8) {
            let color = Rgb::new(r, g, b);
            let text = color.to_string();
            prop_assert_eq!(text.len(), 7);
            prop_assert_eq!(text.to_lowercase(), text.clone());
            prop_assert_eq!(text.parse::<Rgb>(), Ok(color));
            prop_assert_eq!(text.to_uppercase().parse::<Rgb>(), Ok(color));
        }

        #[test]
        fn serde_round_trip(r: u8, g: u8, b: u8) {
            let color = Rgb::new(r, g, b);
            let json = serde_json::to_string(&color).unwrap();
            prop_assert_eq!(serde_json::from_str::<Rgb>(&json).unwrap(), color);
        }

        #[test]
        fn linear_is_monotonic_and_bounded(a: u8, b: u8) {
            let la = Rgb::new(a, 0, 0).to_linear()[0];
            let lb = Rgb::new(b, 0, 0).to_linear()[0];
            prop_assert!((0.0..=1.0).contains(&la));
            if a < b {
                prop_assert!(la < lb);
            }
        }
    }
}
