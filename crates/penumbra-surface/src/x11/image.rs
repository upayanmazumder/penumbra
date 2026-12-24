//! The `PutImage` fallback for surfaces that offer only opaque alpha.

use std::sync::Arc;

use penumbra_core::EffectUniforms;
use penumbra_render::image::RgbaImage;
use x11rb::connection::{Connection as _, RequestConnection as _};
use x11rb::protocol::xproto::{ConnectionExt as _, Gcontext, ImageFormat, ImageOrder, Window};
use x11rb::xcb_ffi::XCBConnection;

use super::protocol;
use crate::SurfaceError;
use crate::context::Context;
use crate::strip::Rect;

/// Draws offscreen and uploads the pixels with `PutImage`.
pub(super) struct ImageTarget {
    conn: Arc<XCBConnection>,
    window: Window,
    gc: Gcontext,
    width: u32,
    height: u32,
    msb_first: bool,
}

impl ImageTarget {
    pub(super) fn new(
        conn: &Arc<XCBConnection>,
        window: Window,
        rect: Rect,
    ) -> Result<Self, SurfaceError> {
        let gc = conn.generate_id().map_err(protocol)?;
        conn.create_gc(gc, window, &Default::default())
            .map_err(protocol)?;
        Ok(Self {
            conn: conn.clone(),
            window,
            gc,
            width: rect.width,
            height: rect.height,
            msb_first: conn.setup().image_byte_order == ImageOrder::MSB_FIRST,
        })
    }

    pub(super) fn render(&mut self, ctx: &Context, u: &EffectUniforms) -> Result<(), SurfaceError> {
        let image =
            ctx.registry
                .render_offscreen(&ctx.gpu, ctx.effect(), self.width, self.height, u)?;
        let data = to_argb32(&image, self.msb_first);
        let row = self.width as usize * 4;
        // Leave room for the request header in each chunk.
        let max_rows = ((self.conn.maximum_request_bytes().saturating_sub(64)) / row).max(1);
        for (i, chunk) in data.chunks(row * max_rows).enumerate() {
            let rows = chunk.len() / row;
            let y = i * max_rows;
            self.conn
                .put_image(
                    ImageFormat::Z_PIXMAP,
                    self.window,
                    self.gc,
                    self.width as u16,
                    rows as u16,
                    0,
                    y as i16,
                    0,
                    32,
                    chunk,
                )
                .map_err(protocol)?;
        }
        Ok(())
    }
}

impl Drop for ImageTarget {
    fn drop(&mut self) {
        let _ = self.conn.free_gc(self.gc);
    }
}

/// Converts straight-alpha RGBA to premultiplied 32-bit ARGB pixels in server byte order.
pub(super) fn to_argb32(image: &RgbaImage, msb_first: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(image.as_raw().len());
    for pixel in image.pixels() {
        let [r, g, b, a] = pixel.0;
        let premultiply = |c: u8| ((u16::from(c) * u16::from(a) + 127) / 255) as u8;
        let (r, g, b) = (premultiply(r), premultiply(g), premultiply(b));
        if msb_first {
            out.extend_from_slice(&[a, r, g, b]);
        } else {
            out.extend_from_slice(&[b, g, r, a]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use penumbra_render::image::Rgba;
    use proptest::prelude::*;
    use rstest::rstest;

    #[rstest]
    #[case([255, 128, 0, 255], false, [0, 128, 255, 255])]
    #[case([255, 128, 0, 255], true, [255, 255, 128, 0])]
    #[case([200, 100, 50, 0], false, [0, 0, 0, 0])]
    #[case([255, 255, 255, 128], false, [128, 128, 128, 128])]
    fn pixels_are_premultiplied_argb(
        #[case] rgba: [u8; 4],
        #[case] msb_first: bool,
        #[case] expected: [u8; 4],
    ) {
        let image = RgbaImage::from_pixel(1, 1, Rgba(rgba));
        assert_eq!(to_argb32(&image, msb_first), expected);
    }

    proptest! {
        #[test]
        fn color_never_exceeds_alpha(r: u8, g: u8, b: u8, a: u8) {
            let image = RgbaImage::from_pixel(1, 1, Rgba([r, g, b, a]));
            let out = to_argb32(&image, false);
            prop_assert!(out[0] <= a && out[1] <= a && out[2] <= a);
            prop_assert_eq!(out[3], a);
        }
    }
}
