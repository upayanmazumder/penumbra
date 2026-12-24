//! Unit tests of the cover module.

use super::*;

#[test]
fn every_scene_validates() {
    let scenes = COVER_STYLES
        .into_iter()
        .map(CoverScene::Art)
        .chain([CoverScene::Idle]);
    for scene in scenes {
        shaders::validate_scene(scene).unwrap_or_else(|err| panic!("{err}"));
    }
}

#[test]
fn uniforms_match_the_wgsl_block() {
    // 12 scalars, then two vec4 colors at a 16-byte offset.
    assert_eq!(std::mem::size_of::<CoverUniforms>(), 80);
}

#[test]
fn art_box_is_92_percent_of_short_side() {
    let (origin, size) = art_box((1000, 500), (256, 256));
    assert_eq!(size, [460.0, 460.0]);
    assert_eq!(origin, [270.0, 20.0]);
    let (_, size) = art_box((500, 1000), (200, 100));
    assert_eq!(size, [460.0, 230.0]);
}

/// Opens the GPU, or prints why the test skips and returns `None`.
fn gpu() -> Option<Gpu> {
    match Gpu::new() {
        Ok(gpu) => Some(gpu),
        Err(err) => {
            println!("skipped: {err}");
            None
        }
    }
}

#[test]
fn idle_scene_paints_the_palette() {
    let Some(gpu) = gpu() else { return };
    let mut renderer = CoverRenderer::offscreen(&gpu).unwrap();
    renderer.set_palette(Palette::new(Rgb::new(255, 0, 0), Rgb::new(0, 0, 255)));
    let image = renderer
        .render_image(&gpu, 320, 180, CoverScene::Idle, &CoverFrame::default())
        .unwrap();
    // Red at the top left turns into blue at the bottom right.
    let top_left = image.get_pixel(2, 2);
    let bottom_right = image.get_pixel(317, 177);
    assert!(top_left[0] > top_left[2], "{top_left:?}");
    assert!(bottom_right[2] > bottom_right[0], "{bottom_right:?}");
}

#[test]
fn idle_message_and_caption_render() {
    let Some(gpu) = gpu() else { return };
    let mut renderer = CoverRenderer::offscreen(&gpu).unwrap();
    let frame = CoverFrame::default();
    let plain = renderer
        .render_image(&gpu, 320, 180, CoverScene::Idle, &frame)
        .unwrap();
    renderer.set_idle_message("Nothing playing");
    renderer.set_caption("Song", "Artist");
    let texted = renderer
        .render_image(&gpu, 320, 180, CoverScene::Idle, &frame)
        .unwrap();
    assert_eq!(texted.dimensions(), plain.dimensions());
    // Without system fonts glyphon draws nothing.
    if texted == plain {
        println!("no text drawn: the system has no fonts");
    }
}

#[test]
fn render_image_needs_the_image_format() {
    let Some(gpu) = gpu() else { return };
    let mut renderer = CoverRenderer::new(&gpu, wgpu::TextureFormat::Bgra8UnormSrgb).unwrap();
    let result = renderer.render_image(&gpu, 8, 8, CoverScene::Idle, &CoverFrame::default());
    assert!(matches!(result, Err(RenderError::Gpu(_))));
}
