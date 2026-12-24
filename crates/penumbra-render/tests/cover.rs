//! Offscreen tests of the cover styles.

mod common;

use penumbra_render::cover::{COVER_STYLES, CoverFrame, CoverStyle, render_cover_offscreen};
use penumbra_render::image;

fn gradient(size: u32) -> image::RgbaImage {
    image::RgbaImage::from_fn(size, size, |x, y| {
        let r = (x * 255 / (size - 1)) as u8;
        let g = (y * 255 / (size - 1)) as u8;
        image::Rgba([r, g, 255 - r / 2, 255])
    })
}

#[test]
fn every_style_renders_a_gradient() {
    let Some(gpu) = common::gpu() else { return };
    let art = gradient(256);
    let frame = CoverFrame {
        time: 3.0,
        beat: 0.7,
    };
    for style in COVER_STYLES {
        let image =
            render_cover_offscreen(&gpu, &art, "Gradient Test", style, 320, 240, &frame).unwrap();
        assert_eq!(image.dimensions(), (320, 240));
        assert!(image.pixels().all(|p| p[3] == 255), "{style:?} is opaque");
        // The box center shows art, so it is not the black clear color.
        let center = image.get_pixel(160, 120);
        assert!(
            center[0] > 0 || center[1] > 0 || center[2] > 0,
            "{style:?} center {center:?}"
        );
    }
}

#[test]
fn original_shows_the_art_in_the_box() {
    let Some(gpu) = common::gpu() else { return };
    let art = image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 0, 0, 255]));
    let image = render_cover_offscreen(
        &gpu,
        &art,
        "",
        CoverStyle::Original,
        200,
        100,
        &CoverFrame::default(),
    )
    .unwrap();
    // The box is 92 × 92 px, centered.
    assert_eq!(image.get_pixel(100, 50).0, [255, 0, 0, 255]);
    // The backdrop at the left is darkened red.
    let side = image.get_pixel(10, 50);
    assert!(side[0] > 0 && side[0] < 200, "{side:?}");
}
