//! wgpu pipeline + bind group layout construction for the tilemap renderer.
//!
//! Mirrors the structure of `acacia-render2d::pipeline`: free functions that
//! produce the shader module, the tilemap-specific bind group layouts, and
//! the render pipeline. The shader's group-0 view uniform and group-2 atlas
//! (texture + sampler) bindings match the sprite renderer's bit-for-bit. Group
//! 0 goes further and takes the sprite renderer's layout *object*: tilemap
//! draws bind `SpriteViewBuffer`'s bind group there, and a bind group is only
//! valid for the layout it was created from, so a structurally identical
//! layout of its own would fail every draw.
//!
//! Tilemap-only group 1 holds the per-draw `TilemapInfo` uniform (binding 0),
//! the visible-tile storage buffer (binding 1), the per-tile UV lookup table
//! storage buffer (binding 2), the per-cell grid-coord storage buffer
//! (binding 3, only consumed by isometric layers), and the per-tile quad
//! geometry table (binding 4).

use std::collections::BTreeSet;

use acacia_gpu::api::{
    BindGroupLayout, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendComponent,
    BlendFactor, BlendOperation, BlendState, BufferBindingType, ColorTargetState, ColorWrites,
    FragmentState, MultisampleState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    PrimitiveState, PrimitiveTopology, RenderPipeline, RenderPipelineDescriptor, ShaderModule,
    ShaderModuleDescriptor, ShaderStages, TextureFormat, VertexState,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render2d::SpriteTargetSpace;
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

/// Compile the tilemap WGSL shader for a `color_format` target holding
/// `space`'s light.
pub fn compile_tilemap_shader(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    color_format: TextureFormat,
    space: SpriteTargetSpace,
) -> Result<ShaderModule, ShaderError> {
    let name = match space {
        SpriteTargetSpace::Display | SpriteTargetSpace::Linear => TILEMAP_SHADER,
        SpriteTargetSpace::SceneReferred => TILEMAP_SCENE_REFERRED_SHADER,
    };
    let package = shaders
        .package(&VariantKey::new(name, target_defines(color_format, space)))?
        .clone();
    Ok(gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("acacia.render2d.shader"),
        package: &package,
    })?)
}

/// Bind group layout for group 1 (per-draw tilemap info uniform, visible-
/// tile storage buffer, per-tile UV lookup table, per-cell grid-coord
/// table, and per-tile quad-geometry table). Vertex-only since the fragment
/// shader only samples the atlas.
pub fn info_tiles_bind_group_layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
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
    gpu: &GpuDevice,
    shader: &ShaderModule,
    view_bgl: &BindGroupLayout,
    info_tiles_bgl: &BindGroupLayout,
    atlas_bgl: &BindGroupLayout,
    desc: TilemapPipelineDescriptor,
) -> Result<RenderPipeline, GpuError> {
    let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("acacia.render2d.pipeline_layout"),
        bind_group_layouts: &[Some(view_bgl), Some(info_tiles_bgl), Some(atlas_bgl)],
        immediate_size: 0,
    })?;
    gpu.create_render_pipeline(&RenderPipelineDescriptor {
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
            compilation_options: PipelineCompilationOptions::default(),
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

pub(crate) const TILEMAP_SHADER: &str = "tilemap";
pub(crate) const TILEMAP_SCENE_REFERRED_SHADER: &str = "tilemap_scene_referred";

fn target_defines(color_format: TextureFormat, space: SpriteTargetSpace) -> BTreeSet<String> {
    let define = match space {
        SpriteTargetSpace::SceneReferred => Some("SCENE_REFERRED_TARGET"),
        SpriteTargetSpace::Linear => None,
        SpriteTargetSpace::Display if color_format.is_srgb() => None,
        SpriteTargetSpace::Display => Some("TARGET_NEEDS_SRGB_ENCODE"),
    };
    define.into_iter().map(str::to_string).collect()
}
