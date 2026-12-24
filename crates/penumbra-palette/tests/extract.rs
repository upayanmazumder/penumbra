//! Acceptance tests for palette extraction. Every fixture is built in code.

use std::io::Cursor;

use image::{DynamicImage, ImageFormat, Rgb as Pixel, RgbImage};
use penumbra_core::{Palette, Rgb};
use penumbra_palette::{PaletteError, extract, extract_image};
use proptest::prelude::*;

/// OKLab lightness and hue in degrees of an sRGB color.
fn lightness_and_hue(color: Rgb) -> (f32, f32) {
    let [r, g, b] = color.to_linear();
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    let lightness = 0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s;
    let a = 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s;
    let bb = 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s;
    (lightness, bb.atan2(a).to_degrees().rem_euclid(360.0))
}

fn hue_gap(a: f32, b: f32) -> f32 {
    let gap = (a - b).rem_euclid(360.0);
    gap.min(360.0 - gap)
}

fn encode(img: &RgbImage, format: ImageFormat) -> image::ImageResult<Vec<u8>> {
    let mut bytes = Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(img.clone()).write_to(&mut bytes, format)?;
    Ok(bytes.into_inner())
}

fn half_red_half_blue() -> RgbImage {
    RgbImage::from_fn(64, 64, |x, _| {
        if x < 32 {
            Pixel([255, 0, 0])
        } else {
            Pixel([0, 0, 255])
        }
    })
}

fn gradient() -> RgbImage {
    RgbImage::from_fn(96, 80, |x, y| {
        Pixel([(x * 2) as u8, (y * 3) as u8, ((x + y) % 256) as u8])
    })
}

#[test]
fn same_bytes_give_the_same_palette() {
    let bytes = encode(&gradient(), ImageFormat::Png).unwrap();
    let first = extract(&bytes).unwrap();
    let second = extract(&bytes).unwrap();
    assert_eq!(first, second);
}

#[test]
fn half_red_half_blue_gives_red_and_blue() {
    let Palette { primary, secondary } = extract_image(&half_red_half_blue().into());
    let red_hue = lightness_and_hue(Rgb::new(255, 0, 0)).1;
    let blue_hue = lightness_and_hue(Rgb::new(0, 0, 255)).1;
    let hues = [lightness_and_hue(primary).1, lightness_and_hue(secondary).1];
    let near = |target: f32| hues.iter().any(|&h| hue_gap(h, target) < 20.0);
    assert!(near(red_hue), "no red-ish color in {primary} {secondary}");
    assert!(near(blue_hue), "no blue-ish color in {primary} {secondary}");
}

#[test]
fn black_image_gives_a_light_enough_palette() {
    let black = RgbImage::from_pixel(64, 64, Pixel([0, 0, 0]));
    let palette = extract(&encode(&black, ImageFormat::Png).unwrap()).unwrap();
    for color in [palette.primary, palette.secondary] {
        let (l, _) = lightness_and_hue(color);
        assert!(l >= 0.45, "{color} has L {l}");
    }
    assert_ne!(palette.primary, palette.secondary);
}

#[test]
fn white_image_gives_a_usable_palette() {
    let white = RgbImage::from_pixel(64, 64, Pixel([255, 255, 255]));
    let palette = extract_image(&white.into());
    for color in [palette.primary, palette.secondary] {
        let (l, _) = lightness_and_hue(color);
        assert!(l <= 0.85, "{color} has L {l}");
    }
}

#[test]
fn decodes_jpeg_png_and_webp() {
    for format in [ImageFormat::Jpeg, ImageFormat::Png, ImageFormat::WebP] {
        let bytes = encode(&half_red_half_blue(), format).unwrap();
        assert!(extract(&bytes).is_ok(), "{format:?} failed");
    }
}

#[test]
fn truncated_jpeg_is_a_decode_error() {
    let bytes = encode(&gradient(), ImageFormat::Jpeg).unwrap();
    let truncated = &bytes[..bytes.len() / 4];
    assert!(matches!(extract(truncated), Err(PaletteError::Decode(_))));
}

#[test]
fn garbage_is_a_decode_error() {
    assert!(matches!(
        extract(b"not an image"),
        Err(PaletteError::Decode(_))
    ));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn solid_colors_stay_in_the_lightness_range(r: u8, g: u8, b: u8) {
        let img = RgbImage::from_pixel(8, 8, Pixel([r, g, b]));
        let palette = extract_image(&img.into());
        for color in [palette.primary, palette.secondary] {
            let (l, _) = lightness_and_hue(color);
            prop_assert!((0.45..=0.85).contains(&l), "{} has L {}", color, l);
        }
    }
}
