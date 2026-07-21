//! wgpu pipeline + bind group layout construction for the tilemap renderer.
//!
//! Mirrors the structure of `acacia-render2d::pipeline`: free functions that
//! produce the shader module, the tilemap-specific bind group layouts, and
//! the render pipeline. The view bind group layout and the atlas bind group
//! layout are deliberately reused from `acacia-render2d` — the shader's
//! group-0 view uniform and group-2 atlas (texture + sampler) bindings
//! match the sprite renderer's bit-for-bit, so a `SpriteViewBuffer` and a
//! sprite-side atlas bind group both bind cleanly into this pipeline.
//!
//! Tilemap-only group 1 holds the per-draw `TilemapInfo` uniform (binding 0),
//! the visible-tile storage buffer (binding 1), the per-tile UV lookup table
//! storage buffer (binding 2), the per-cell grid-coord storage buffer
//! (binding 3, only consumed by isometric layers), and the per-tile quad
//! geometry table (binding 4).

use wgpu::{
    BindGroupLayout, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendComponent,
    BlendFactor, BlendOperation, BlendState, BufferBindingType, ColorTargetState, ColorWrites,
    Device, FragmentState, MultisampleState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    PrimitiveState, PrimitiveTopology, RenderPipeline, RenderPipelineDescriptor, ShaderModule,
    ShaderModuleDescriptor, ShaderSource, ShaderStages, TextureFormat, VertexState,
};

use crate::TILEMAP_SHADER_SRC;

/// Compile the tilemap WGSL shader.
pub fn compile_tilemap_shader(device: &Device) -> ShaderModule {
    device.create_shader_module(ShaderModuleDescriptor {
        label: Some("acacia.render2d.shader"),
        source: ShaderSource::Wgsl(TILEMAP_SHADER_SRC.into()),
    })
}

/// Bind group layout for group 1 (per-draw tilemap info uniform, visible-
/// tile storage buffer, per-tile UV lookup table, per-cell grid-coord
/// table, and per-tile quad-geometry table). Vertex-only since the fragment
/// shader only samples the atlas.
pub fn info_tiles_bind_group_layout(device: &Device) -> BindGroupLayout {
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("acacia.render2d.info_tiles_bgl"),
        entries: &[
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 2,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 3,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 4,
                visibility: ShaderStages::VERTEX,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
        ],
    })
}

/// Premultiplied alpha blend state. Tilemap layers are always opaque per
/// the sort-key contract, but the colour target may still be alpha-aware
/// (the atlas pixels can carry alpha for cutout tiles). Premultiplied is
/// the default that matches sprite's `AlphaMode::Premultiplied`.
fn premultiplied_blend() -> BlendState {
    BlendState {
        color: BlendComponent {
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::OneMinusSrcAlpha,
            operation: BlendOperation::Add,
        },
        alpha: BlendComponent {
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::OneMinusSrcAlpha,
            operation: BlendOperation::Add,
        },
    }
}

/// Configuration for building the tilemap render pipeline.
#[derive(Debug, Clone, Copy)]
pub struct TilemapPipelineDescriptor {
    pub color_format: TextureFormat,
    pub sample_count: u32,
}

/// Build the tilemap render pipeline. `view_bgl` and `atlas_bgl` come from
/// `acacia-render2d` so the view uniform + atlas bindings stay compatible
/// between the sprite and tilemap features.
pub fn create_tilemap_pipeline(
    device: &Device,
    shader: &ShaderModule,
    view_bgl: &BindGroupLayout,
    info_tiles_bgl: &BindGroupLayout,
    atlas_bgl: &BindGroupLayout,
    desc: TilemapPipelineDescriptor,
) -> RenderPipeline {
    let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("acacia.render2d.pipeline_layout"),
        bind_group_layouts: &[Some(view_bgl), Some(info_tiles_bgl), Some(atlas_bgl)],
        immediate_size: 0,
    });
    let fragment_constants = target_color_constants(desc.color_format);

    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("acacia.render2d.pipeline"),
        layout: Some(&layout),
        vertex: VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: PipelineCompilationOptions::default(),
        },
        fragment: Some(FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(ColorTargetState {
                format: desc.color_format,
                blend: Some(premultiplied_blend()),
                write_mask: ColorWrites::ALL,
            })],
            compilation_options: PipelineCompilationOptions {
                constants: &fragment_constants,
                ..Default::default()
            },
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..PrimitiveState::default()
        },
        depth_stencil: None,
        multisample: MultisampleState {
            count: desc.sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

fn target_color_constants(color_format: TextureFormat) -> [(&'static str, f64); 1] {
    [(
        "TARGET_NEEDS_SRGB_ENCODE",
        if color_format.is_srgb() { 0.0 } else { 1.0 },
    )]
}
