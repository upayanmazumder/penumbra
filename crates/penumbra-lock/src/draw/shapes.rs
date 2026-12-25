//! The shape pipeline: rounded rectangles and triangles over the cover.

use std::num::NonZeroU64;

use bytemuck::{Pod, Zeroable};
use penumbra_render::{Gpu, wgpu};

const SOURCE: &str = include_str!("shapes.wgsl");

/// What a shape draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    RoundedRect,
    TriangleRight,
    TriangleLeft,
}

/// One shape in physical px. The color is linear and straight alpha.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Pod, Zeroable)]
pub(crate) struct Shape {
    pub(crate) rect: [f32; 4],
    pub(crate) color: [f32; 4],
    pub(crate) params: [f32; 4],
}

impl Shape {
    pub(crate) fn new(kind: Kind, rect: [f32; 4], color: [f32; 4], radius: f32) -> Self {
        let kind = match kind {
            Kind::RoundedRect => 0.0,
            Kind::TriangleRight => 1.0,
            Kind::TriangleLeft => 2.0,
        };
        Self {
            rect,
            color,
            params: [kind, radius, 0.0, 0.0],
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
struct Screen {
    size: [f32; 2],
    pad: [f32; 2],
}

/// Draws a list of shapes in one instanced call.
#[derive(Debug)]
pub(crate) struct ShapePipeline {
    pipeline: wgpu::RenderPipeline,
    screen: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    instances: wgpu::Buffer,
    capacity: usize,
    count: u32,
}

const ATTRIBUTES: [wgpu::VertexAttribute; 3] =
    wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4];

impl ShapePipeline {
    pub(crate) fn new(gpu: &Gpu, format: wgpu::TextureFormat) -> Self {
        let layout = gpu
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("penumbra-lock shapes"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(std::mem::size_of::<Screen>() as u64),
                    },
                    count: None,
                }],
            });
        let screen = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("penumbra-lock screen"),
            size: std::mem::size_of::<Screen>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("penumbra-lock shapes"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: screen.as_entire_binding(),
            }],
        });
        let pipeline = create_pipeline(gpu, &layout, format);
        let capacity = 64;
        Self {
            pipeline,
            screen,
            bind_group,
            instances: instance_buffer(gpu, capacity),
            capacity,
            count: 0,
        }
    }

    /// Uploads the shapes of the next frame.
    pub(crate) fn prepare(&mut self, gpu: &Gpu, size: (u32, u32), shapes: &[Shape]) {
        if shapes.len() > self.capacity {
            self.capacity = shapes.len().next_power_of_two();
            self.instances = instance_buffer(gpu, self.capacity);
        }
        let screen = Screen {
            size: [size.0 as f32, size.1 as f32],
            pad: [0.0; 2],
        };
        gpu.queue
            .write_buffer(&self.screen, 0, bytemuck::bytes_of(&screen));
        gpu.queue
            .write_buffer(&self.instances, 0, bytemuck::cast_slice(shapes));
        self.count = u32::try_from(shapes.len()).unwrap_or(u32::MAX);
    }

    pub(crate) fn render(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        pass.draw(0..6, 0..self.count);
    }
}

fn instance_buffer(gpu: &Gpu, capacity: usize) -> wgpu::Buffer {
    gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("penumbra-lock shape instances"),
        size: (capacity * std::mem::size_of::<Shape>()) as u64,
        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn create_pipeline(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let module = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("penumbra-lock shapes"),
            source: wgpu::ShaderSource::Wgsl(SOURCE.into()),
        });
    let pipeline_layout = gpu
        .device
        .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("penumbra-lock shapes"),
            bind_group_layouts: &[Some(layout)],
            immediate_size: 0,
        });
    gpu.device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("penumbra-lock shapes"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("shape_vs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Shape>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &ATTRIBUTES,
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("shape_fs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_validates() {
        let module = naga_parse(SOURCE);
        assert!(module.is_ok(), "{module:?}");
    }

    fn naga_parse(source: &str) -> Result<(), String> {
        let module =
            naga::front::wgsl::parse_str(source).map_err(|err| err.emit_to_string(source))?;
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::default(),
        )
        .validate(&module)
        .map(|_| ())
        .map_err(|err| err.emit_to_string(source))
    }
}
