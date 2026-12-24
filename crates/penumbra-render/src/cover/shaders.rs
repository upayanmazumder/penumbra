//! Cover shaders, bind groups and pipelines.

use std::num::NonZeroU64;

use super::art::ArtTexture;
use super::{CoverStyle, CoverUniforms, style_name};
use crate::{Gpu, RenderError};

const COMMON: &str = include_str!("common.wgsl");

fn style_source(style: CoverStyle) -> &'static str {
    match style {
        CoverStyle::Original => include_str!("original.wgsl"),
        CoverStyle::Dots => include_str!("dots.wgsl"),
        CoverStyle::Ascii => include_str!("ascii.wgsl"),
        CoverStyle::Poster => include_str!("poster.wgsl"),
        CoverStyle::Mosaic => include_str!("mosaic.wgsl"),
    }
}

pub(super) fn bind_group_layout(gpu: &Gpu) -> wgpu::BindGroupLayout {
    let texture = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    gpu.device
        .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("penumbra cover"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: NonZeroU64::new(
                            std::mem::size_of::<CoverUniforms>() as u64
                        ),
                    },
                    count: None,
                },
                texture(1),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture(3),
            ],
        })
}

pub(super) fn bind_group(
    gpu: &Gpu,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    art: &ArtTexture,
    sampler: &wgpu::Sampler,
    glyphs: &wgpu::TextureView,
) -> wgpu::BindGroup {
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("penumbra cover"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(&art.view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: wgpu::BindingResource::TextureView(glyphs),
            },
        ],
    })
}

/// Parses and validates a style shader with naga.
pub(super) fn validate_style(style: CoverStyle) -> Result<String, RenderError> {
    let file = format!("cover/{}.wgsl", style_name(style));
    let source = format!("{COMMON}\n{}", style_source(style));
    let module = naga::front::wgsl::parse_str(&source).map_err(|err| RenderError::Shader {
        file: file.clone(),
        line: err.location(&source).map_or(1, |l| l.line_number),
        col: err.location(&source).map_or(1, |l| l.line_position),
        message: err.message().to_owned(),
    })?;
    naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    )
    .validate(&module)
    .map_err(|err| RenderError::Shader {
        file,
        line: err.location(&source).map_or(1, |l| l.line_number),
        col: err.location(&source).map_or(1, |l| l.line_position),
        message: err.as_inner().to_string(),
    })?;
    Ok(source)
}

pub(super) fn create_pipeline(
    gpu: &Gpu,
    layout: &wgpu::PipelineLayout,
    format: wgpu::TextureFormat,
    style: CoverStyle,
) -> Result<wgpu::RenderPipeline, RenderError> {
    let source = validate_style(style)?;
    let scope = gpu.device.push_error_scope(wgpu::ErrorFilter::Validation);
    let module = gpu
        .device
        .create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(style_name(style)),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
    let pipeline = gpu
        .device
        .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(style_name(style)),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("cover_vs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("cover_fs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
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
