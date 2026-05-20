//! wgpu pipeline + bind group layout construction for the sprite renderer.
//!
//! Exposed as plain functions so the render plugin and integration tests can
//! both build pipelines without depending on a project-wide pipeline cache.
//!
//! Shader at [crate::shaders] / `sprite.wgsl` is included at compile time so
//! the pipeline can be built without filesystem access (works in headless
//! tests and downstream consumers without a shader directory).

use bytemuck::{Pod, Zeroable};
use wgpu::{
    BindGroupLayout, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendComponent,
    BlendFactor, BlendOperation, BlendState, BufferBindingType, ColorTargetState, ColorWrites,
    Device, FragmentState, MultisampleState, PipelineCompilationOptions, PipelineLayoutDescriptor,
    PrimitiveState, PrimitiveTopology, RenderPipeline, RenderPipelineDescriptor,
    SamplerBindingType, ShaderModule, ShaderModuleDescriptor, ShaderSource, ShaderStages,
    TextureFormat, TextureSampleType, TextureViewDimension, VertexAttribute, VertexBufferLayout,
    VertexFormat, VertexState, VertexStepMode,
};

use crate::instance;
use crate::sprite_asset::AlphaMode;

/// Source for [`sprite.wgsl`] — embedded into the binary at compile time.
pub const SPRITE_SHADER_SRC: &str = include_str!("shaders/sprite.wgsl");

/// One vertex of the shared unit quad. Layout matches the shader's slot-0
/// vertex input: `@location(0) corner: vec2<f32>, @location(1) uv: vec2<f32>`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct SpriteQuadVertex {
    pub corner: [f32; 2],
    pub uv: [f32; 2],
}

/// The four vertices of the unit quad: corners in `[0, 1]²` with matching UVs.
pub const UNIT_QUAD_VERTICES: [SpriteQuadVertex; 4] = [
    SpriteQuadVertex {
        corner: [0.0, 0.0],
        uv: [0.0, 0.0],
    },
    SpriteQuadVertex {
        corner: [1.0, 0.0],
        uv: [1.0, 0.0],
    },
    SpriteQuadVertex {
        corner: [1.0, 1.0],
        uv: [1.0, 1.0],
    },
    SpriteQuadVertex {
        corner: [0.0, 1.0],
        uv: [0.0, 1.0],
    },
];

/// Six indices for two triangles covering the unit quad.
pub const UNIT_QUAD_INDICES: [u16; 6] = [0, 1, 2, 0, 2, 3];

/// View uniform: 4x4 view-projection matrix the shader applies to world
/// positions before output.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ViewUniform {
    pub view_projection: [[f32; 4]; 4],
}

/// Vertex buffer layout for [`SpriteQuadVertex`].
pub fn quad_vertex_buffer_layout() -> VertexBufferLayout<'static> {
    const ATTRS: &[VertexAttribute] = &[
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
    ];
    VertexBufferLayout {
        array_stride: std::mem::size_of::<SpriteQuadVertex>() as u64,
        step_mode: VertexStepMode::Vertex,
        attributes: ATTRS,
    }
}

/// Compile the sprite WGSL shader. Naga errors out at this call site if the
/// shader has any syntax / binding / type mismatch; the result is reused for
/// every pipeline derived from it.
pub fn compile_sprite_shader(device: &Device) -> ShaderModule {
    device.create_shader_module(ShaderModuleDescriptor {
        label: Some("acacia.sprite.shader"),
        source: ShaderSource::Wgsl(SPRITE_SHADER_SRC.into()),
    })
}

/// Bind group layout for group 0 (per-frame view uniform).
pub fn view_bind_group_layout(device: &Device) -> BindGroupLayout {
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("acacia.sprite.view_bgl"),
        entries: &[BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::VERTEX,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// Bind group layout for group 1 (per-atlas texture + sampler).
pub fn atlas_bind_group_layout(device: &Device) -> BindGroupLayout {
    device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("acacia.sprite.atlas_bgl"),
        entries: &[
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// Blend state for the chosen `AlphaMode`. Mirrors the contract documented in
/// the plan: premultiplied → `(One, OneMinusSrcAlpha)`; straight → `(SrcAlpha,
/// OneMinusSrcAlpha)`.
pub fn blend_state_for(alpha_mode: AlphaMode) -> BlendState {
    match alpha_mode {
        AlphaMode::Premultiplied => BlendState {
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
        },
        AlphaMode::Straight => BlendState {
            color: BlendComponent {
                src_factor: BlendFactor::SrcAlpha,
                dst_factor: BlendFactor::OneMinusSrcAlpha,
                operation: BlendOperation::Add,
            },
            alpha: BlendComponent {
                src_factor: BlendFactor::One,
                dst_factor: BlendFactor::OneMinusSrcAlpha,
                operation: BlendOperation::Add,
            },
        },
    }
}

/// Configuration for building a sprite render pipeline.
#[derive(Debug, Clone, Copy)]
pub struct SpritePipelineDescriptor {
    /// Output color format (e.g., `Rgba8UnormSrgb` for the swapchain).
    pub color_format: TextureFormat,
    /// MSAA sample count (must match the `RenderGraph::sample_count()` of
    /// the consuming graph).
    pub sample_count: u32,
    /// Alpha mode → blend state choice.
    pub alpha_mode: AlphaMode,
}

/// Build the sprite render pipeline. The caller owns + reuses the result
/// across draws.
pub fn create_sprite_pipeline(
    device: &Device,
    shader: &ShaderModule,
    view_bgl: &BindGroupLayout,
    atlas_bgl: &BindGroupLayout,
    desc: SpritePipelineDescriptor,
) -> RenderPipeline {
    let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("acacia.sprite.pipeline_layout"),
        bind_group_layouts: &[view_bgl, atlas_bgl],
        push_constant_ranges: &[],
    });

    let vertex_layouts = [
        quad_vertex_buffer_layout(),
        instance::vertex_buffer_layout(),
    ];

    device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("acacia.sprite.pipeline"),
        layout: Some(&layout),
        vertex: VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &vertex_layouts,
            compilation_options: PipelineCompilationOptions::default(),
        },
        fragment: Some(FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(ColorTargetState {
                format: desc.color_format,
                blend: Some(blend_state_for(desc.alpha_mode)),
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
        multiview: None,
        cache: None,
    })
}
