//! Backend-neutral pipeline and bind-group layout construction for sprites.
//!
//! Exposed as plain functions so the render plugin and integration tests can
//! both build pipelines without depending on a project-wide pipeline cache.
//!
//! Authored WGSL is exposed only behind `shader-authoring` for the build-time
//! AOT registry. Shipped runtimes resolve immutable packages from the baked
//! [`ShaderLibrary`].

pub mod shader_variants;

use std::collections::BTreeSet;

use acacia_core::CompareFunction;
use acacia_gpu::api::{
    BindGroupLayout, FragmentState, PipelineCompilationOptions, PipelineLayoutDescriptor, RenderPipeline,
    RenderPipelineDescriptor, ShaderModule, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_rhi::{
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendComponent, BlendFactor, BlendOperation,
    BlendState, BufferBindingType, ColorTargetState, ColorWrites, DepthBiasState, DepthStencilState, MultisampleState,
    PrimitiveState, PrimitiveTopology, SamplerBindingType, ShaderStages, StencilFaceState, StencilOperation,
    StencilState, TextureFormat, TextureSampleType, TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};
use bytemuck::{Pod, Zeroable};

use crate::instance;
use crate::sprite_asset::SpriteAlphaEncoding;
use crate::sprite_mask::{MaskStencilOp, SpriteMaskInteraction};

use self::shader_variants::{SPRITE_CULL_SHADER, SPRITE_SHADER};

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

/// View uniform: 4x4 view-projection matrix plus optional `[origin_x, origin_y, step_x, step_y]`
/// world-texel vertex snapping parameters.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ViewUniform {
    pub view_projection: [[f32; 4]; 4],
    pub pixel_snap: [f32; 4],
}

impl ViewUniform {
    pub fn new(view_projection: [[f32; 4]; 4]) -> Self {
        Self {
            view_projection,
            pixel_snap: [0.0; 4],
        }
    }

    #[must_use]
    pub const fn with_pixel_snap(mut self, pixel_snap: [f32; 4]) -> Self {
        self.pixel_snap = pixel_snap;
        self
    }
}

/// The light a sprite target holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpriteTargetSpace {
    /// The colours the display shows, which a non-sRGB format stores encoded.
    Display,
    /// A 3D camera's linear `hdr`, which holds its pre-exposed scene light.
    /// Sprites are display-referred, written into it as authored, and nothing
    /// encodes them.
    SceneReferred,
    /// The display's colours as linear light, unencoded whatever the format,
    /// as the 2D lighting pass reads the lit sprites before it stores them in
    /// its own target.
    Linear,
}

/// Resolve the baked sprite package for `color_format`, `alpha_mode` and the
/// light the target holds, and create its backend shader module. Premultiplied
/// and straight atlases need separate modules because only the premultiplied
/// variant scales RGB by the tint alpha.
pub fn compile_sprite_shader(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    color_format: TextureFormat,
    alpha_mode: SpriteAlphaEncoding,
    space: SpriteTargetSpace,
) -> Result<ShaderModule, ShaderError> {
    let package = shaders
        .package(&VariantKey::new(
            SPRITE_SHADER,
            sprite_defines(color_format, alpha_mode, space),
        ))?
        .clone();
    Ok(gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("acacia.render2d.shader"),
        package: &package,
    })?)
}

/// Resolve the baked lit (MRT) sprite package for `color_format` and
/// `alpha_mode`. It emits `@location(0)` color, as linear light for the 2D
/// lighting pass to light and encode for its target, and `@location(1)` float
/// normal (`Rgba16Float`; see [`SPRITE_NORMAL_FORMAT`]). Used by sprite
/// pipelines built with `lit: true` when `LightPlugin2D` is installed.
pub fn compile_sprite_lit_shader(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    color_format: TextureFormat,
    alpha_mode: SpriteAlphaEncoding,
    space: SpriteTargetSpace,
) -> Result<ShaderModule, ShaderError> {
    let mut defines = sprite_defines(color_format, alpha_mode, SpriteTargetSpace::Linear);
    let name = if space == SpriteTargetSpace::SceneReferred {
        defines.insert("FORWARD_LIGHTING".to_string());
        "sprite_world_lit"
    } else {
        "sprite_lit"
    };
    let package = shaders.package(&VariantKey::new(name, defines))?.clone();
    Ok(gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("acacia.render2d.shader_lit"),
        package: &package,
    })?)
}

/// Resolve the baked bindless sprite shader for `color_format` and `space`.
/// Under `BINDLESS`, both alpha modes share one `(One, OneMinusSrcAlpha)`
/// pipeline and branch per instance from `sorted_meta`.
pub(crate) fn compile_sprite_bindless_shader(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    color_format: TextureFormat,
    space: SpriteTargetSpace,
) -> Result<ShaderModule, ShaderError> {
    let package = shaders
        .package(&VariantKey::new(
            SPRITE_SHADER,
            sprite_bindless_defines(color_format, space),
        ))?
        .clone();
    Ok(gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("acacia.render2d.shader_bindless"),
        package: &package,
    })?)
}

/// Resolve the baked bindless lit sprite shader for `space`.
#[cfg(feature = "lighting-2d")]
pub(crate) fn compile_sprite_lit_bindless_shader(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    space: SpriteTargetSpace,
) -> Result<ShaderModule, ShaderError> {
    let mut defines = BTreeSet::new();
    defines.insert("BINDLESS".to_string());
    let name = if space == SpriteTargetSpace::SceneReferred {
        defines.insert("FORWARD_LIGHTING".to_string());
        "sprite_world_lit"
    } else {
        "sprite_lit"
    };
    let package = shaders.package(&VariantKey::new(name, defines))?.clone();
    Ok(gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("acacia.render2d.shader_lit_bindless"),
        package: &package,
    })?)
}

/// Resolve the baked GPU sprite cull/pack/slice compute shader.
pub(crate) fn compile_sprite_cull_shader(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
) -> Result<ShaderModule, ShaderError> {
    let package = shaders
        .package(&VariantKey::new(SPRITE_CULL_SHADER, BTreeSet::new()))?
        .clone();
    Ok(gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("acacia.render2d.shader_cull"),
        package: &package,
    })?)
}

/// Bind group layout for group 0 (per-frame view uniform).
pub fn view_bind_group_layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT,
            ty: BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }])
        .with_label("acacia.render2d.view_bgl"),
    )
}

/// Bind group layout for group 1 (per-atlas texture + sampler).
pub fn atlas_bind_group_layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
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
        ])
        .with_label("acacia.render2d.atlas_bgl"),
    )
}

/// Bind group layout for group 2 (per-atlas normal-map texture + sampler).
/// Same shape as [`atlas_bind_group_layout`] but used by the lit pipeline
/// variant. Only created when `LightPlugin2D` is installed; the unlit
/// pipeline does not include this layout.
pub fn normal_bind_group_layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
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
        ])
        .with_label("acacia.render2d.normal_bgl"),
    )
}

/// Bind group layout for group 1 under `BINDLESS`:
/// binding 0 = `binding_array<texture_2d<f32>>` of length `capacity`,
/// binding 1 = shared nearest sampler,
/// binding 2 = shared linear sampler,
/// binding 3 = read-only `sorted_meta` storage buffer (read in vertex stage).
pub(crate) fn bindless_atlas_bind_group_layout(gpu: &GpuDevice, capacity: u32) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: Some(capacity),
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 2,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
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
        ])
        .with_label("acacia.render2d.bindless_atlas_bgl"),
    )
}

/// Bind group layout for group 2 under `BINDLESS` lit mode:
/// binding 0 = `binding_array<texture_2d<f32>>` of length `capacity`,
/// binding 1 = shared nearest sampler,
/// binding 2 = shared linear sampler.
#[cfg(feature = "lighting-2d")]
pub(crate) fn bindless_normal_bind_group_layout(gpu: &GpuDevice, capacity: u32) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &BindGroupLayoutDescriptor::new(vec![
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: Some(capacity),
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 2,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
        ])
        .with_label("acacia.render2d.bindless_normal_bgl"),
    )
}

/// Color format used for the `sprite_normal` MRT attachment when the sprite
/// pass runs in lit mode.
///
/// `Rgba16Float`, not `Rgba8Snorm`: `Rgba8Snorm` lacks
/// the `RENDER_ATTACHMENT` capability across most wgpu backends (validated
/// against the wgpu format table), and the sprite pass needs to *write* to
/// this texture, not just sample it. `Rgba16Float` is the smallest renderable
/// format that round-trips a signed-normalized 3-component normal with
/// enough precision, and matches the existing 3D normal-buffer choice at
/// `crates/acacia-material/src/pbr_features.rs:50`.
pub const SPRITE_NORMAL_FORMAT: acacia_rhi::TextureFormat = acacia_rhi::TextureFormat::Rgba16Float;

/// Depth-stencil attachment format used by the 2D sprite pass when any
/// [`crate::SpriteMask`] or masked draw is active in a `Camera2D` view.
pub const SPRITE_STENCIL_FORMAT: TextureFormat = TextureFormat::Depth24PlusStencil8;

/// Depth-stencil state for a 2D draw participating in the sprite pass when a
/// stencil attachment is active. Returns `None` when `stencil_format` is `None`.
pub fn sprite_stencil_depth_state(
    stencil_format: Option<TextureFormat>,
    mask_interaction: SpriteMaskInteraction,
) -> Option<DepthStencilState> {
    let format = stencil_format?;
    let compare = match mask_interaction {
        SpriteMaskInteraction::None => CompareFunction::Always,
        SpriteMaskInteraction::VisibleInsideMask => CompareFunction::NotEqual,
        SpriteMaskInteraction::VisibleOutsideMask => CompareFunction::Equal,
    };
    let face = StencilFaceState {
        compare,
        fail_op: StencilOperation::Keep,
        depth_fail_op: StencilOperation::Keep,
        pass_op: StencilOperation::Keep,
    };
    Some(DepthStencilState {
        format,
        depth_write_enabled: Some(false),
        depth_compare: Some(CompareFunction::Always),
        stencil: StencilState {
            front: face,
            back: face,
            read_mask: 0xff,
            write_mask: 0x00,
        },
        bias: DepthBiasState::default(),
    })
}

/// Blend state for the chosen `AlphaMode`. Mirrors the contract documented in
/// the plan: premultiplied → `(One, OneMinusSrcAlpha)`; straight → `(SrcAlpha,
/// OneMinusSrcAlpha)`.
pub fn blend_state_for(alpha_mode: SpriteAlphaEncoding) -> BlendState {
    match alpha_mode {
        SpriteAlphaEncoding::Premultiplied => BlendState {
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
        SpriteAlphaEncoding::Straight => BlendState {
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
pub struct SpritePipelineDescriptor<'a> {
    /// Previous view matrices for the world-sprite motion entry points.
    pub motion_layout: Option<&'a BindGroupLayout>,
    /// Output color format (e.g., `Rgba8UnormSrgb` for the swapchain).
    pub color_format: TextureFormat,
    /// MSAA sample count (must match the sample count of the target the
    /// pipeline draws into).
    pub sample_count: u32,
    /// The format of the depth a 3D camera drew, which the sprites are
    /// tested against without writing it. `None` draws without depth.
    pub depth_format: Option<TextureFormat>,
    /// Alpha mode → blend state choice.
    pub alpha_mode: SpriteAlphaEncoding,
    /// Lit sprites bind a normal map at group 2. Camera2D writes a second
    /// normal attachment; world lighting also binds group 3 and writes its
    /// lit scene colour directly. Selected when `LightPlugin2D` is installed.
    pub lit: bool,
}

/// Build the sprite render pipeline. The caller owns + reuses the result
/// across draws.
///
/// `shader` must be the module compiled for `desc.color_format` and
/// `desc.alpha_mode`: [`compile_sprite_shader`], or
/// [`compile_sprite_lit_shader`] when `desc.lit == true`.
///
/// `normal_bgl` is only consulted when `desc.lit == true`; pass `None` for
/// the unlit pipeline. Passing `None` while `lit == true` is a programmer
/// error and panics with a clear message.
pub fn create_sprite_pipeline(
    gpu: &GpuDevice,
    shader: &ShaderModule,
    view_bgl: &BindGroupLayout,
    atlas_bgl: &BindGroupLayout,
    normal_bgl: Option<&BindGroupLayout>,
    lighting_bgl: Option<&BindGroupLayout>,
    desc: SpritePipelineDescriptor<'_>,
) -> Result<RenderPipeline, GpuError> {
    create_sprite_pipeline_with_depth_stencil(
        gpu,
        shader,
        view_bgl,
        atlas_bgl,
        normal_bgl,
        lighting_bgl,
        desc,
        sprite_depth_state(desc.depth_format),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn create_sprite_pipeline_with_depth_stencil(
    gpu: &GpuDevice,
    shader: &ShaderModule,
    view_bgl: &BindGroupLayout,
    atlas_bgl: &BindGroupLayout,
    normal_bgl: Option<&BindGroupLayout>,
    lighting_bgl: Option<&BindGroupLayout>,
    desc: SpritePipelineDescriptor<'_>,
    depth_stencil: Option<DepthStencilState>,
) -> Result<RenderPipeline, GpuError> {
    let label = if desc.motion_layout.is_some() {
        "acacia.render2d.pipeline_motion"
    } else if desc.lit {
        "acacia.render2d.pipeline_lit"
    } else {
        "acacia.render2d.pipeline"
    };
    let mut layouts = vec![Some(view_bgl), Some(atlas_bgl)];
    if let Some(motion) = desc.motion_layout {
        layouts.push(Some(motion));
    }
    if desc.lit {
        layouts.push(Some(normal_bgl.expect("lit sprites require the normal layout")));
    }
    if let Some(lighting) = lighting_bgl {
        layouts.push(Some(lighting));
    }
    let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("acacia.render2d.pipeline_layout"),
        bind_group_layouts: &layouts,
        immediate_size: 0,
    })?;

    let mut vertex_layouts = vec![
        acacia_render::unit_quad_vertex_buffer_layout(std::mem::size_of::<SpriteQuadVertex>() as u64),
        instance::vertex_buffer_layout(),
    ];
    if desc.motion_layout.is_some() {
        vertex_layouts.push(crate::render_feature::motion::previous_vertex_layout());
    }

    let color_target = ColorTargetState {
        format: desc.color_format,
        blend: Some(blend_state_for(desc.alpha_mode)),
        write_mask: ColorWrites::ALL,
    };
    // The normal target has no blend: each fragment writes its tangent-space
    // normal directly, replacing whatever was there. Light overlap is
    // resolved later in the `light2d` pass — there's no need for the sprite
    // pass to combine normals across draws (the topmost sprite per pixel
    // owns the normal, matching what the color target does for opaque
    // sprites).
    let normal_target = ColorTargetState {
        format: SPRITE_NORMAL_FORMAT,
        blend: None,
        write_mask: ColorWrites::ALL,
    };

    let motion_targets = [Some(ColorTargetState {
        format: acacia_render::motion::MOTION_FORMAT,
        blend: None,
        write_mask: ColorWrites::ALL,
    })];
    let lit_targets = [Some(color_target), Some(normal_target)];
    let unlit_targets = [Some(color_target)];
    let targets: &[Option<ColorTargetState>] = if desc.motion_layout.is_some() {
        &motion_targets
    } else if desc.lit && lighting_bgl.is_none() {
        &lit_targets
    } else {
        &unlit_targets
    };
    gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: VertexState {
            module: shader,
            entry_point: Some(if desc.motion_layout.is_some() {
                "vs_motion"
            } else {
                "vs_main"
            }),
            buffers: &vertex_layouts,
            compilation_options: PipelineCompilationOptions::default(),
        },
        fragment: Some(FragmentState {
            module: shader,
            entry_point: Some(if desc.motion_layout.is_some() {
                "fs_motion"
            } else {
                "fs_main"
            }),
            targets,
            compilation_options: PipelineCompilationOptions::default(),
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..PrimitiveState::default()
        },
        depth_stencil,
        multisample: MultisampleState {
            count: desc.sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

/// Build the pipeline that writes a [`crate::SpriteMask`] silhouette into the
/// hardware stencil attachment (`IncrementClamp` or `DecrementClamp`, zero
/// colour writes).
#[allow(clippy::too_many_arguments)]
pub(crate) fn create_sprite_mask_pipeline(
    gpu: &GpuDevice,
    shader: &ShaderModule,
    view_bgl: &BindGroupLayout,
    atlas_bgl: &BindGroupLayout,
    color_format: TextureFormat,
    sample_count: u32,
    stencil_format: TextureFormat,
    lit: bool,
    op: MaskStencilOp,
) -> Result<RenderPipeline, GpuError> {
    let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("acacia.render2d.mask_pipeline_layout"),
        bind_group_layouts: &[Some(view_bgl), Some(atlas_bgl)],
        immediate_size: 0,
    })?;
    let vertex_layouts = [
        acacia_render::unit_quad_vertex_buffer_layout(std::mem::size_of::<SpriteQuadVertex>() as u64),
        instance::vertex_buffer_layout(),
    ];
    let no_write = |format| {
        Some(ColorTargetState {
            format,
            blend: None,
            write_mask: ColorWrites::empty(),
        })
    };
    let lit_targets = [no_write(color_format), no_write(SPRITE_NORMAL_FORMAT)];
    let unlit_targets = [no_write(color_format)];
    let targets: &[Option<ColorTargetState>] = if lit { &lit_targets } else { &unlit_targets };
    let pass_op = match op {
        MaskStencilOp::Increment => StencilOperation::IncrementClamp,
        MaskStencilOp::Decrement => StencilOperation::DecrementClamp,
    };
    let face = StencilFaceState {
        compare: CompareFunction::Always,
        fail_op: StencilOperation::Keep,
        depth_fail_op: StencilOperation::Keep,
        pass_op,
    };
    gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(match (lit, op) {
            (false, MaskStencilOp::Increment) => "acacia.render2d.mask_inc",
            (false, MaskStencilOp::Decrement) => "acacia.render2d.mask_dec",
            (true, MaskStencilOp::Increment) => "acacia.render2d.mask_inc_lit",
            (true, MaskStencilOp::Decrement) => "acacia.render2d.mask_dec_lit",
        }),
        layout: Some(&layout),
        vertex: VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &vertex_layouts,
            compilation_options: PipelineCompilationOptions::default(),
        },
        fragment: Some(FragmentState {
            module: shader,
            entry_point: Some("fs_mask"),
            targets,
            compilation_options: PipelineCompilationOptions::default(),
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..PrimitiveState::default()
        },
        depth_stencil: Some(DepthStencilState {
            format: stencil_format,
            depth_write_enabled: Some(false),
            depth_compare: Some(CompareFunction::Always),
            stencil: StencilState {
                front: face,
                back: face,
                read_mask: 0xff,
                write_mask: 0xff,
            },
            bias: DepthBiasState::default(),
        }),
        multisample: MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

/// Build the pipeline that fills a camera's viewport with the pass's blend
/// constant. `shader` is a sprite module built for `color_format`, the lit one
/// when `lit` is set, which also fills the normal target.
pub fn create_sprite_fill_pipeline(
    gpu: &GpuDevice,
    shader: &ShaderModule,
    color_format: TextureFormat,
    sample_count: u32,
    depth_format: Option<TextureFormat>,
    lit: bool,
) -> Result<RenderPipeline, GpuError> {
    create_sprite_fill_pipeline_with_depth_stencil(
        gpu,
        shader,
        color_format,
        sample_count,
        sprite_depth_state(depth_format),
        lit,
    )
}

pub(crate) fn create_sprite_fill_pipeline_with_depth_stencil(
    gpu: &GpuDevice,
    shader: &ShaderModule,
    color_format: TextureFormat,
    sample_count: u32,
    depth_stencil: Option<DepthStencilState>,
    lit: bool,
) -> Result<RenderPipeline, GpuError> {
    let layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("acacia.render2d.fill_pipeline_layout"),
        bind_group_layouts: &[],
        immediate_size: 0,
    })?;
    let constant = BlendComponent {
        src_factor: BlendFactor::Constant,
        dst_factor: BlendFactor::Zero,
        operation: BlendOperation::Add,
    };
    let color_target = ColorTargetState {
        format: color_format,
        blend: Some(BlendState {
            color: constant,
            alpha: constant,
        }),
        write_mask: ColorWrites::ALL,
    };
    let normal_target = ColorTargetState {
        format: SPRITE_NORMAL_FORMAT,
        blend: None,
        write_mask: ColorWrites::ALL,
    };
    let lit_targets = [Some(color_target), Some(normal_target)];
    let unlit_targets = [Some(color_target)];
    let targets: &[Option<ColorTargetState>] = if lit { &lit_targets } else { &unlit_targets };
    gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(if lit {
            "acacia.render2d.fill_pipeline_lit"
        } else {
            "acacia.render2d.fill_pipeline"
        }),
        layout: Some(&layout),
        vertex: VertexState {
            module: shader,
            entry_point: Some("vs_clear"),
            buffers: &[],
            compilation_options: PipelineCompilationOptions::default(),
        },
        fragment: Some(FragmentState {
            module: shader,
            entry_point: Some("fs_clear"),
            targets,
            compilation_options: PipelineCompilationOptions::default(),
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..PrimitiveState::default()
        },
        depth_stencil,
        multisample: MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}

fn sprite_depth_state(depth_format: Option<TextureFormat>) -> Option<DepthStencilState> {
    depth_format.map(|format| DepthStencilState {
        format,
        depth_write_enabled: Some(false),
        depth_compare: Some(CompareFunction::LessEqual),
        stencil: StencilState::default(),
        bias: Default::default(),
    })
}

fn sprite_defines(
    color_format: TextureFormat,
    alpha_mode: SpriteAlphaEncoding,
    space: SpriteTargetSpace,
) -> BTreeSet<String> {
    let mut defines = BTreeSet::new();
    if space == SpriteTargetSpace::Display && !color_format.is_srgb() {
        defines.insert("TARGET_NEEDS_SRGB_ENCODE".to_string());
    }
    if alpha_mode == SpriteAlphaEncoding::Premultiplied {
        defines.insert("PREMULTIPLIED_ALPHA".to_string());
    }
    defines
}

fn sprite_bindless_defines(color_format: TextureFormat, space: SpriteTargetSpace) -> BTreeSet<String> {
    let mut defines = BTreeSet::new();
    defines.insert("BINDLESS".to_string());
    if space == SpriteTargetSpace::Display && !color_format.is_srgb() {
        defines.insert("TARGET_NEEDS_SRGB_ENCODE".to_string());
    }
    defines
}

#[cfg(test)]
#[path = "tests/pipeline/mod.rs"]
mod tests;
