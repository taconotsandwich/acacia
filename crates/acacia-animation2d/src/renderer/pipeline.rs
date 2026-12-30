//! Backend-neutral GPU pipeline and shader compilation for 2D skeletal draws.

use std::collections::BTreeSet;

use acacia_gpu::api::{
    BindGroupLayout, FragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor, RenderPipeline,
    RenderPipelineDescriptor, ShaderModule, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render2d::{RenderPassTarget2D, SPRITE_NORMAL_FORMAT, SpriteTargetSpace};
use acacia_rhi::{
    BlendComponent, BlendFactor, BlendOperation, BlendState, ColorTargetState, ColorWrites, MultisampleState,
    PrimitiveState, PrimitiveTopology, VertexAttribute, VertexBufferLayout, VertexFormat, VertexStepMode,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use crate::renderer::SkeletonVertex2D;
use crate::shaders::{SKELETON2D_LIT_SHADER_NAME, SKELETON2D_SHADER_NAME};
use crate::skeleton::SlotBlendMode;

const VERTEX_ATTRIBUTES: [VertexAttribute; 8] = [
    VertexAttribute {
        format: VertexFormat::Float32x2,
        offset: 0,
        shader_location: 0,
    },
    VertexAttribute {
        format: VertexFormat::Float32x2,
        offset: 8,
        shader_location: 1,
    },
    VertexAttribute {
        format: VertexFormat::Float32x4,
        offset: 16,
        shader_location: 2,
    },
    VertexAttribute {
        format: VertexFormat::Float32x4,
        offset: 32,
        shader_location: 3,
    },
    VertexAttribute {
        format: VertexFormat::Float32x4,
        offset: 48,
        shader_location: 4,
    },
    VertexAttribute {
        format: VertexFormat::Float32x4,
        offset: 64,
        shader_location: 5,
    },
    VertexAttribute {
        format: VertexFormat::Float32x4,
        offset: 80,
        shader_location: 6,
    },
    VertexAttribute {
        format: VertexFormat::Uint32,
        offset: 96,
        shader_location: 7,
    },
];

/// Cache key identifying one compiled 2D skeletal [`RenderPipeline`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct SkeletonPipelineKey2D {
    pub target: RenderPassTarget2D,
    pub blend_mode: SlotBlendMode,
    pub premultiplied_alpha: bool,
}

/// Vertex buffer layout for [`SkeletonVertex2D`] (100-byte stride, 8 attributes).
pub fn skeleton_vertex_buffer_layout() -> VertexBufferLayout {
    VertexBufferLayout {
        array_stride: core::mem::size_of::<SkeletonVertex2D>() as u64,
        step_mode: VertexStepMode::Vertex,
        attributes: VERTEX_ATTRIBUTES.to_vec(),
    }
}

/// Premultiplied-output [`BlendState`] for all four [`SlotBlendMode`]s.
///
/// `skeleton2d.wgsl` always emits premultiplied RGB (`encoded * tint_alpha` for
/// premultiplied atlases, `encoded * sampled.a * tint_alpha` for straight-alpha
/// atlases), so transparent texels (`src_a = 0, src_rgb = 0`) leave the
/// destination unchanged under every mode, `Multiply` included.
pub const fn blend_state_for_slot_mode(mode: SlotBlendMode) -> BlendState {
    let alpha = BlendComponent {
        src_factor: BlendFactor::One,
        dst_factor: BlendFactor::OneMinusSrcAlpha,
        operation: BlendOperation::Add,
    };
    let color = match mode {
        SlotBlendMode::Normal => BlendComponent {
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::OneMinusSrcAlpha,
            operation: BlendOperation::Add,
        },
        SlotBlendMode::Additive => BlendComponent {
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::One,
            operation: BlendOperation::Add,
        },
        SlotBlendMode::Multiply => BlendComponent {
            src_factor: BlendFactor::Dst,
            dst_factor: BlendFactor::OneMinusSrcAlpha,
            operation: BlendOperation::Add,
        },
        SlotBlendMode::Screen => BlendComponent {
            src_factor: BlendFactor::One,
            dst_factor: BlendFactor::OneMinusSrc,
            operation: BlendOperation::Add,
        },
    };
    BlendState { color, alpha }
}

/// Computes the exact WGSL preprocessor define set for `target` and
/// `premultiplied_alpha`. Lit MRT passes keep linear color for `Light2D` and
/// never define `TARGET_NEEDS_SRGB_ENCODE`.
pub fn skeleton_shader_defines(target: RenderPassTarget2D, premultiplied_alpha: bool) -> BTreeSet<String> {
    let mut defines = BTreeSet::new();
    if premultiplied_alpha {
        defines.insert("PREMULTIPLIED_ALPHA".to_owned());
    }
    if target.lit {
        defines.insert("LIT".to_owned());
    } else if target.space == SpriteTargetSpace::Display && !target.color_format.is_srgb() {
        defines.insert("TARGET_NEEDS_SRGB_ENCODE".to_owned());
    }
    defines
}

/// Resolves and creates the backend [`ShaderModule`] for `target` and
/// `premultiplied_alpha` from `shaders`.
pub fn compile_skeleton_shader(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    target: RenderPassTarget2D,
    premultiplied_alpha: bool,
) -> Result<ShaderModule, ShaderError> {
    let set_name = if target.lit {
        SKELETON2D_LIT_SHADER_NAME
    } else {
        SKELETON2D_SHADER_NAME
    };
    let defines = skeleton_shader_defines(target, premultiplied_alpha);
    let package = shaders.package(&VariantKey::new(set_name, defines))?.clone();
    Ok(gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("acacia.animation2d.skeleton_shader"),
        package: &package,
    })?)
}

/// Creates a [`RenderPipeline`] for `key`, sharing `view_bgl` (group 0) and
/// `atlas_bgl` (group 1) with `SpriteRenderResources` and binding `normal_bgl`
/// at group 2 when `key.target.lit` is `true`.
pub fn create_skeleton_pipeline(
    gpu: &GpuDevice,
    shader: &ShaderModule,
    view_bgl: &BindGroupLayout,
    atlas_bgl: &BindGroupLayout,
    normal_bgl: &BindGroupLayout,
    key: SkeletonPipelineKey2D,
) -> Result<RenderPipeline, GpuError> {
    let lit_layouts = [Some(view_bgl), Some(atlas_bgl), Some(normal_bgl)];
    let unlit_layouts = [Some(view_bgl), Some(atlas_bgl)];
    let bind_group_layouts: &[Option<&BindGroupLayout>] = if key.target.lit { &lit_layouts } else { &unlit_layouts };
    let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("acacia.animation2d.skeleton_pipeline_layout"),
        bind_group_layouts,
        immediate_size: 0,
    })?;
    let color = ColorTargetState {
        format: key.target.color_format,
        blend: Some(blend_state_for_slot_mode(key.blend_mode)),
        write_mask: ColorWrites::ALL,
    };
    let normal = ColorTargetState {
        format: SPRITE_NORMAL_FORMAT,
        blend: None,
        write_mask: ColorWrites::ALL,
    };
    let lit_targets = [Some(color), Some(normal)];
    let unlit_targets = [Some(color)];
    let targets: &[Option<ColorTargetState>] = if key.target.lit { &lit_targets } else { &unlit_targets };
    let vertex_buffers = [skeleton_vertex_buffer_layout()];
    gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("acacia.animation2d.skeleton_pipeline"),
        layout: Some(&layout),
        vertex: VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &vertex_buffers,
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
        depth_stencil: acacia_render2d::sprite_stencil_depth_state(
            key.target.stencil_format,
            key.target.mask_interaction,
        ),
        multisample: MultisampleState {
            count: key.target.sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}
