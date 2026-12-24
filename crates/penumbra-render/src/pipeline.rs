//! Pipelines, uniform buffers and readback shared by every target.

use std::collections::HashMap;
use std::num::NonZeroU64;

use penumbra_core::EffectUniforms;

use crate::effect::{EffectRegistry, FRAGMENT_ENTRY, UNIFORM_SIZE, UNPREMULTIPLY, VERTEX_ENTRY};
use crate::{Gpu, RenderError};

/// The uniform buffer and bind group of one effect target.
#[derive(Debug)]
pub(crate) struct EffectBinding {
    pub(crate) buffer: wgpu::Buffer,
    pub(crate) bind_group: wgpu::BindGroup,
}

/// Effect pipelines by name for one texture format and alpha handling.
#[derive(Debug)]
pub(crate) struct EffectPipelines {
    layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    unpremultiply: bool,
    cache: HashMap<String, wgpu::RenderPipeline>,
}

impl EffectPipelines {
    pub(crate) fn new(gpu: &Gpu, format: wgpu::TextureFormat, unpremultiply: bool) -> Self {
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("penumbra uniforms"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(u64::from(UNIFORM_SIZE)),
                    },
                    count: None,
                }],
            });
        let pipeline_layout = gpu
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("penumbra effect"),
                bind_group_layouts: &[Some(&layout)],
                immediate_size: 0,
            });
        Self {
            layout,
            pipeline_layout,
            format,
            unpremultiply,
            cache: HashMap::new(),
        }
    }

    /// Makes a uniform buffer and its bind group.
    pub(crate) fn binding(&self, gpu: &Gpu) -> EffectBinding {
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("penumbra uniforms"),
            size: u64::from(UNIFORM_SIZE),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("penumbra uniforms"),
            layout: &self.layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        EffectBinding { buffer, bind_group }
    }

    /// Drops every cached pipeline, for example after a registry swap.
    pub(crate) fn clear(&mut self) {
        self.cache.clear();
    }

    pub(crate) fn get(
        &mut self,
        gpu: &Gpu,
        registry: &EffectRegistry,
        name: &str,
    ) -> Result<&wgpu::RenderPipeline, RenderError> {
        if !self.cache.contains_key(name) {
            let pipeline = self.create(gpu, registry, name)?;
            self.cache.insert(name.to_owned(), pipeline);
        }
        self.cache
            .get(name)
            .ok_or_else(|| RenderError::UnknownEffect(name.to_owned()))
    }

    fn create(
        &self,
        gpu: &Gpu,
        registry: &EffectRegistry,
        name: &str,
    ) -> Result<wgpu::RenderPipeline, RenderError> {
        let effect = registry.get(name)?;
        let constants = [(UNPREMULTIPLY, if self.unpremultiply { 1.0 } else { 0.0 })];
        let options = wgpu::PipelineCompilationOptions {
            constants: &constants,
            ..Default::default()
        };
        let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let pipeline = gpu
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(&self.pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &effect.module,
                    entry_point: Some(VERTEX_ENTRY),
                    compilation_options: options.clone(),
                    buffers: &[],
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &effect.module,
                    entry_point: Some(FRAGMENT_ENTRY),
                    compilation_options: options,
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            });
        match pollster::block_on(scope.pop()) {
            Some(err) => Err(RenderError::Gpu(err.to_string())),
            None => Ok(pipeline),
        }
    }
}

/// Records one fullscreen draw of `effect` into `view`.
pub(crate) fn draw_effect(
    gpu: &Gpu,
    pipelines: &mut EffectPipelines,
    registry: &EffectRegistry,
    binding: &EffectBinding,
    view: &wgpu::TextureView,
    effect: &str,
    u: &EffectUniforms,
) -> Result<wgpu::CommandEncoder, RenderError> {
    let pipeline = pipelines.get(gpu, registry, effect)?;
    gpu.queue.write_buffer(&binding.buffer, 0, u.as_bytes());
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("penumbra effect"),
        });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("penumbra effect"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &binding.bind_group, &[]);
        pass.draw(0..3, 0..1);
    }
    Ok(encoder)
}

/// The format of offscreen render targets: sRGB-encoded RGBA8.
pub(crate) const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Makes an offscreen texture that can be read back.
pub(crate) fn offscreen_texture(gpu: &Gpu, width: u32, height: u32) -> wgpu::Texture {
    gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("penumbra offscreen"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: OFFSCREEN_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    })
}

/// Submits `encoder` with a copy of `texture` and returns the pixels.
pub(crate) fn read_back(
    gpu: &Gpu,
    mut encoder: wgpu::CommandEncoder,
    texture: &wgpu::Texture,
) -> Result<image::RgbaImage, RenderError> {
    let width = texture.width();
    let height = texture.height();
    let row = width * 4;
    let padded =
        row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("penumbra readback"),
        size: u64::from(padded) * u64::from(height),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(height),
            },
        },
        texture.size(),
    );
    gpu.queue.submit([encoder.finish()]);
    let slice = buffer.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        let _ = tx.send(result);
    });
    gpu.wait()?;
    rx.recv()
        .map_err(|err| RenderError::Gpu(err.to_string()))?
        .map_err(|err| RenderError::Gpu(err.to_string()))?;
    let data = slice
        .get_mapped_range()
        .map_err(|err| RenderError::Gpu(err.to_string()))?;
    let mut pixels = Vec::with_capacity(row as usize * height as usize);
    for line in data.chunks(padded as usize) {
        pixels.extend_from_slice(&line[..row as usize]);
    }
    drop(data);
    buffer.unmap();
    image::RgbaImage::from_raw(width, height, pixels)
        .ok_or_else(|| RenderError::Gpu("readback size mismatch".to_owned()))
}
