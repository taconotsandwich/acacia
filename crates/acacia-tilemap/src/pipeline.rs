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
//! the tilemap's resident cell grid storage buffer (binding 1), the per-tile
//! UV lookup table storage buffer (binding 2), and the per-tile quad
//! geometry table (binding 3).

use std::collections::BTreeSet;

use acacia_gpu::api::{
    BindGroupLayout, FragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor, RenderPipeline,
    RenderPipelineDescriptor, ShaderModule, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render2d::{
    RenderPassTarget2D, SPRITE_NORMAL_FORMAT, SpriteMaskInteraction, SpriteTargetSpace, sprite_stencil_depth_state,
};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendComponent, BlendFactor, BlendOperation,
    BlendState, BufferBindingType, ColorTargetState, ColorWrites, MultisampleState, PrimitiveState, PrimitiveTopology,
    ShaderStages, TextureFormat,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

/// Compile the tilemap WGSL shader for the pass `target`.
pub fn compile_tilemap_shader(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    target: RenderPassTarget2D,
) -> Result<ShaderModule, ShaderError> {
    let name = if target.lit { TILEMAP_LIT_SHADER } else { TILEMAP_SHADER };
    let package = shaders.package(&VariantKey::new(name, target_defines(target)))?.clone();
    Ok(gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("acacia.render2d.shader"),
        package: &package,
    })?)
}

/// Bind group layout for group 1 (per-draw tilemap info uniform, resident
/// cell grid, per-tile UV lookup table, per-tile quad-geometry table, and
/// tint table). Vertex-only: the vertex shader passes each cell's tint on,
/// and the fragment shader only samples the atlas.
pub fn info_tiles_bind_group_layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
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
        ])
        .with_label("acacia.render2d.info_tiles_bgl"),
    )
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
    /// The pass also writes the sprite normal target 2D lighting reads.
    pub lit: bool,
    /// Depth-stencil attachment format when the sprite pass activates stencil.
    pub stencil_format: Option<TextureFormat>,
    /// Stencil test for this tilemap draw when `stencil_format` is `Some`.
    pub mask_interaction: SpriteMaskInteraction,
}

/// Build the tilemap render pipeline. `view_bgl`, `atlas_bgl`, and `normal_bgl`
/// come from `acacia-render2d` so view, atlas, and normal-map bindings stay
/// compatible across 2D render contributors. Unlit pipelines bind groups 0..=2;
/// lit pipelines bind group 3 (`normal_bgl`) for companion tileset normal maps.
pub fn create_tilemap_pipeline(
    gpu: &GpuDevice,
    shader: &ShaderModule,
    view_bgl: &BindGroupLayout,
    info_tiles_bgl: &BindGroupLayout,
    atlas_bgl: &BindGroupLayout,
    normal_bgl: Option<&BindGroupLayout>,
    desc: TilemapPipelineDescriptor,
) -> Result<RenderPipeline, GpuError> {
    let lit_layouts = [
        Some(view_bgl),
        Some(info_tiles_bgl),
        Some(atlas_bgl),
        desc.lit
            .then(|| normal_bgl.expect("lit tilemaps require the normal layout")),
    ];
    let unlit_layouts = [Some(view_bgl), Some(info_tiles_bgl), Some(atlas_bgl)];
    let bind_group_layouts: &[Option<&BindGroupLayout>] = if desc.lit { &lit_layouts } else { &unlit_layouts };
    let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("acacia.render2d.pipeline_layout"),
        bind_group_layouts,
        immediate_size: 0,
    })?;
    let color = ColorTargetState {
        format: desc.color_format,
        blend: Some(premultiplied_blend()),
        write_mask: ColorWrites::ALL,
    };
    // A tile's normal replaces what lies under it, as a sprite's does.
    let normal = ColorTargetState {
        format: SPRITE_NORMAL_FORMAT,
        blend: None,
        write_mask: ColorWrites::ALL,
    };
    let lit_targets = [Some(color), Some(normal)];
    let unlit_targets = [Some(color)];
    let targets: &[Option<ColorTargetState>] = if desc.lit { &lit_targets } else { &unlit_targets };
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
            targets,
            compilation_options: PipelineCompilationOptions::default(),
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..PrimitiveState::default()
        },
        depth_stencil: sprite_stencil_depth_state(desc.stencil_format, desc.mask_interaction),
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
pub(crate) const TILEMAP_LIT_SHADER: &str = "tilemap_lit";

fn target_defines(target: RenderPassTarget2D) -> BTreeSet<String> {
    // A lit pass holds the linear light the 2D lighting pass lights, and the
    // normals it lights them with.
    let define = match target.space {
        _ if target.lit => Some("LIT_TARGET"),
        SpriteTargetSpace::SceneReferred | SpriteTargetSpace::Linear => None,
        SpriteTargetSpace::Display if target.color_format.is_srgb() => None,
        SpriteTargetSpace::Display => Some("TARGET_NEEDS_SRGB_ENCODE"),
    };
    define.into_iter().map(str::to_string).collect()
}
