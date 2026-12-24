//! GPU textures for the cover art and the glyph atlas.

use crate::Gpu;

/// The glyph ramp of the `ascii` style, dark to bright.
pub const ASCII_RAMP: &str = " .:-=+*#%@";

/// The largest art side that the renderer keeps. Larger art is scaled down.
const MAX_SIDE: u32 = 2048;

/// The cover art as an sRGB texture with a full mip chain.
#[derive(Debug)]
pub(crate) struct ArtTexture {
    pub(crate) view: wgpu::TextureView,
    pub(crate) size: (u32, u32),
    pub(crate) mip_count: u32,
}

fn mip_count(width: u32, height: u32) -> u32 {
    32 - width.max(height).max(1).leading_zeros()
}

impl ArtTexture {
    pub(crate) fn new(gpu: &Gpu, image: &image::RgbaImage) -> Self {
        let max = MAX_SIDE.min(gpu.device.limits().max_texture_dimension_2d);
        let base = if image.width() > max || image.height() > max {
            let scale = f64::from(max) / f64::from(image.width().max(image.height()));
            let w = ((f64::from(image.width()) * scale) as u32).max(1);
            let h = ((f64::from(image.height()) * scale) as u32).max(1);
            image::imageops::resize(image, w, h, image::imageops::FilterType::Triangle)
        } else if image.width() == 0 || image.height() == 0 {
            image::RgbaImage::from_pixel(1, 1, image::Rgba([16, 16, 16, 255]))
        } else {
            image.clone()
        };
        let (width, height) = base.dimensions();
        let mips = mip_count(width, height);
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("penumbra cover art"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let mut level = base;
        for mip in 0..mips {
            write_level(gpu, &texture, mip, &level);
            let (w, h) = level.dimensions();
            if w == 1 && h == 1 {
                break;
            }
            level = image::imageops::resize(
                &level,
                (w / 2).max(1),
                (h / 2).max(1),
                image::imageops::FilterType::Triangle,
            );
        }
        Self {
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            size: (width, height),
            mip_count: mips,
        }
    }
}

fn write_level(gpu: &Gpu, texture: &wgpu::Texture, mip: u32, level: &image::RgbaImage) {
    let (width, height) = level.dimensions();
    gpu.queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: mip,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        level.as_raw(),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width * 4),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
}

/// Returns the `ascii` glyph atlas: the ramp glyphs side by side, 8×8 px each, one byte per px.
pub(crate) fn glyph_atlas_pixels() -> (u32, u32, Vec<u8>) {
    let count = ASCII_RAMP.chars().count();
    let width = count * 8;
    let mut pixels = vec![0u8; width * 8];
    for (i, ch) in ASCII_RAMP.chars().enumerate() {
        let rows = font8x8::legacy::BASIC_LEGACY
            .get(ch as usize)
            .copied()
            .unwrap_or([0; 8]);
        for (y, row) in rows.iter().enumerate() {
            for x in 0..8 {
                if row & (1 << x) != 0 {
                    pixels[y * width + i * 8 + x] = 255;
                }
            }
        }
    }
    (width as u32, 8, pixels)
}

/// Uploads the glyph atlas.
pub(crate) fn glyph_atlas(gpu: &Gpu) -> wgpu::TextureView {
    let (width, height, pixels) = glyph_atlas_pixels();
    let size = wgpu::Extent3d {
        width,
        height,
        depth_or_array_layers: 1,
    };
    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("penumbra glyph atlas"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    gpu.queue.write_texture(
        texture.as_image_copy(),
        &pixels,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(width),
            rows_per_image: Some(height),
        },
        size,
    );
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mip_counts() {
        assert_eq!(mip_count(1, 1), 1);
        assert_eq!(mip_count(256, 256), 9);
        assert_eq!(mip_count(300, 100), 9);
    }

    #[test]
    fn atlas_has_ten_glyphs_and_a_blank_space() {
        let (width, height, pixels) = glyph_atlas_pixels();
        assert_eq!((width, height), (80, 8));
        let ink = |glyph: usize| {
            (0..8)
                .flat_map(|y| (0..8).map(move |x| (x, y)))
                .filter(|&(x, y)| pixels[y * 80 + glyph * 8 + x] > 0)
                .count()
        };
        assert_eq!(ink(0), 0);
        assert!(ink(1) > 0);
        assert!(ink(9) > ink(1), "@ has more ink than .");
    }
}
