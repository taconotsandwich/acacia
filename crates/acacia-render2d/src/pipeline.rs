//! Backend-neutral pipeline and bind-group layout construction for sprites.
//!
//! Exposed as plain functions so the render plugin and integration tests can
//! both build pipelines without depending on a project-wide pipeline cache.
//!
//! Authored WGSL is exposed only behind `shader-authoring` for the build-time
//! AOT registry. Shipped runtimes resolve immutable packages from the baked
//! [`ShaderLibrary`].

use std::collections::BTreeSet;

use acacia_gpu::api::{
    BindGroupLayout, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, BlendComponent,
    BlendFactor, BlendOperation, BlendState, BufferBindingType, ColorTargetState, ColorWrites,
    CompareFunction, DepthStencilState, FragmentState, MultisampleState,
    PipelineCompilationOptions, PipelineLayoutDescriptor, PrimitiveState, PrimitiveTopology,
    RenderPipeline, RenderPipelineDescriptor, SamplerBindingType, ShaderModule,
    ShaderModuleDescriptor, ShaderStages, StencilState, TextureFormat, TextureSampleType,
    TextureViewDimension, VertexAttribute, VertexBufferLayout, VertexFormat, VertexState,
    VertexStepMode,
};
use acacia_gpu::{GpuDevice, GpuError};
#[cfg(feature = "shader-authoring")]
use acacia_shader::ShaderVariantSet;
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};
use bytemuck::{Pod, Zeroable};

use crate::instance;
use crate::sprite_asset::AlphaMode;

/// Source for [`sprite.wgsl`] — embedded into the binary at compile time.
#[cfg(feature = "shader-authoring")]
pub const SPRITE_SHADER_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/sprite.wgsl"));

/// Source for [`sprite_lit.wgsl`] — the MRT variant emitting color + normal.
/// Selected at pipeline build time when `LightPlugin2D` is installed.
///
/// This remains a separate static module rather than a preprocessor variant of
/// the base sprite shader, so each module has an independent baked package.
#[cfg(feature = "shader-authoring")]
pub const SPRITE_LIT_SHADER_SRC: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/sprite_lit.wgsl"));

/// Every authored WGSL module this crate registers for AOT compilation, as
/// statically enumerable shader variant sets. The lit MRT variant is a separate static module
/// rather than a define of the base sprite shader (see
/// [`SPRITE_LIT_SHADER_SRC`]), so both register with no includes: one variant
/// per atlas alpha mode and target encoding. The base shader's variants for a
/// scene-referred target, such as a 3D camera's or the `hdr` a 2D post chain
/// tone maps, register as a set of their own, which only a player with 2D
/// rendering and either 3D rendering or post effects selects.
///
/// `tests/integration/shader_parse.rs` validates every entry through
/// `acacia_shader::validate_variant_set`; AOT staging enumerates this
/// registry to learn the crate's full shader surface without scanning
/// source.
#[cfg(feature = "shader-authoring")]
pub const SPRITE_SHADER_VARIANTS: &[ShaderVariantSet] = &[SPRITE_VARIANT];

#[cfg(feature = "shader-authoring")]
pub const SPRITE_LIT_SHADER_VARIANTS: &[ShaderVariantSet] = &[SPRITE_LIT_VARIANT];

#[cfg(feature = "shader-authoring")]
pub const SPRITE_SCENE_REFERRED_SHADER_VARIANTS: &[ShaderVariantSet] =
    &[SPRITE_SCENE_REFERRED_VARIANT];

#[cfg(feature = "shader-authoring")]
pub const RENDER2D_SHADER_VARIANTS: &[ShaderVariantSet] = &[
    SPRITE_VARIANT,
    SPRITE_SCENE_REFERRED_VARIANT,
    SPRITE_LIT_VARIANT,
];

#[cfg(feature = "shader-authoring")]
pub const SPRITE_VARIANT: ShaderVariantSet = ShaderVariantSet {
    name: SPRITE_SHADER,
    root_path: "sprite.wgsl",
    root_source: SPRITE_SHADER_SRC,
    includes: &[],
    define_sets: DISPLAY_DEFINE_SETS,
};

/// The base sprite shader drawing into scene-referred light.
#[cfg(feature = "shader-authoring")]
pub const SPRITE_SCENE_REFERRED_VARIANT: ShaderVariantSet = ShaderVariantSet {
    name: SPRITE_SCENE_REFERRED_SHADER,
    root_path: "sprite.wgsl",
    root_source: SPRITE_SHADER_SRC,
    includes: &[],
    define_sets: SCENE_REFERRED_DEFINE_SETS,
};

const SPRITE_SHADER: &str = "sprite";
const SPRITE_SCENE_REFERRED_SHADER: &str = "sprite_scene_referred";

#[cfg(feature = "shader-authoring")]
pub const SPRITE_LIT_VARIANT: ShaderVariantSet = ShaderVariantSet {
    name: "sprite_lit",
    root_path: "sprite_lit.wgsl",
    root_source: SPRITE_LIT_SHADER_SRC,
    includes: &[],
    define_sets: LINEAR_DEFINE_SETS,
};

/// Every define set [`sprite_defines`] can produce for a display target.
/// `PREMULTIPLIED_ALPHA` scales RGB by the tint alpha for premultiplied
/// atlases, whose blend does not apply the source alpha to color;
/// `TARGET_NEEDS_SRGB_ENCODE` encodes the output for non-sRGB targets.
#[cfg(feature = "shader-authoring")]
const DISPLAY_DEFINE_SETS: &[&[&str]] = &[
    &[],
    &["TARGET_NEEDS_SRGB_ENCODE"],
    &["PREMULTIPLIED_ALPHA"],
    &["PREMULTIPLIED_ALPHA", "TARGET_NEEDS_SRGB_ENCODE"],
];

/// Every define set [`sprite_defines`] can produce for a target holding
/// linear display light, where only the atlas alpha mode varies.
#[cfg(feature = "shader-authoring")]
const LINEAR_DEFINE_SETS: &[&[&str]] = &[&[], &["PREMULTIPLIED_ALPHA"]];

/// Every define set [`sprite_defines`] can produce for a scene-referred
/// target, where `SCENE_REFERRED_TARGET` writes linear light scaled by the
/// view's colour scale.
#[cfg(feature = "shader-authoring")]
const SCENE_REFERRED_DEFINE_SETS: &[&[&str]] = &[
    &["SCENE_REFERRED_TARGET"],
    &["PREMULTIPLIED_ALPHA", "SCENE_REFERRED_TARGET"],
];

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
/// positions before output, and the scale a scene-referred target's sprites
/// apply to their colour.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ViewUniform {
    pub view_projection: [[f32; 4]; 4],
    /// Carries the authored colours into the scene-referred light of the
    /// output being rendered, so its tone map's exposure returns them.
    pub color_scale: f32,
    pub _padding: [f32; 3],
}

impl ViewUniform {
    pub fn new(view_projection: [[f32; 4]; 4], color_scale: f32) -> Self {
        Self {
            view_projection,
            color_scale,
            _padding: [0.0; 3],
        }
    }
}

/// The light a sprite target holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpriteTargetSpace {
    /// The colours the display shows, which a non-sRGB format stores encoded.
    Display,
    /// Linear, scene-referred light, as a 3D camera's meshes write it, which a
    /// tone map returns to the display.
    SceneReferred,
    /// The display's colours as linear light, unencoded whatever the format,
    /// as the 2D lighting pass reads the lit sprites before it stores them in
    /// its own target.
    Linear,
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

/// Resolve the baked sprite package for `color_format`, `alpha_mode` and the
/// light the target holds, and create its backend shader module. Premultiplied
/// and straight atlases need separate modules because only the premultiplied
/// variant scales RGB by the tint alpha.
pub fn compile_sprite_shader(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    color_format: TextureFormat,
    alpha_mode: AlphaMode,
    space: SpriteTargetSpace,
) -> Result<ShaderModule, ShaderError> {
    let name = match space {
        SpriteTargetSpace::Display | SpriteTargetSpace::Linear => SPRITE_SHADER,
        SpriteTargetSpace::SceneReferred => SPRITE_SCENE_REFERRED_SHADER,
    };
    let package = shaders
        .package(&VariantKey::new(
            name,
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
    alpha_mode: AlphaMode,
) -> Result<ShaderModule, ShaderError> {
    let package = shaders
        .package(&VariantKey::new(
            "sprite_lit",
            sprite_defines(color_format, alpha_mode, SpriteTargetSpace::Linear),
        ))?
        .clone();
    Ok(gpu.create_shader_module(&ShaderModuleDescriptor {
        label: Some("acacia.render2d.shader_lit"),
        package: &package,
    })?)
}

/// Bind group layout for group 0 (per-frame view uniform).
pub fn view_bind_group_layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("acacia.render2d.view_bgl"),
        entries: &[BindGroupLayoutEntry {
            binding: 0,
            visibility: ShaderStages::VERTEX | ShaderStages::FRAGMENT,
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
pub fn atlas_bind_group_layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("acacia.render2d.atlas_bgl"),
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

/// Bind group layout for group 2 (per-atlas normal-map texture + sampler).
/// Same shape as [`atlas_bind_group_layout`] but used by the lit pipeline
/// variant. Only created when `LightPlugin2D` is installed; the unlit
/// pipeline does not include this layout.
pub fn normal_bind_group_layout(gpu: &GpuDevice) -> Result<BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("acacia.render2d.normal_bgl"),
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

/// Color format used for the `sprite_normal` MRT attachment when the sprite
/// pass runs in lit mode.
///
/// `Rgba16Float`, not the `Rgba8Snorm` quoted in the spec: `Rgba8Snorm` lacks
/// the `RENDER_ATTACHMENT` capability across most wgpu backends (validated
/// against the wgpu format table), and the sprite pass needs to *write* to
/// this texture, not just sample it. `Rgba16Float` is the smallest renderable
/// format that round-trips a signed-normalized 3-component normal with
/// enough precision, and matches the existing 3D normal-buffer choice at
/// `crates/acacia-material/src/pbr_features.rs:50`.
pub const SPRITE_NORMAL_FORMAT: acacia_gpu::api::TextureFormat =
    acacia_gpu::api::TextureFormat::Rgba16Float;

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
    /// MSAA sample count (must match the sample count of the target the
    /// pipeline draws into).
    pub sample_count: u32,
    /// The format of the depth a 3D camera drew, which the sprites are
    /// tested against without writing it. `None` draws without depth.
    pub depth_format: Option<TextureFormat>,
    /// Alpha mode → blend state choice.
    pub alpha_mode: AlphaMode,
    /// Lit variant flag. When `true` the pipeline binds a normal-map
    /// `BindGroupLayout` at group 2 and writes a second `Rgba16Float` color
    /// target ([`SPRITE_NORMAL_FORMAT`]) at `@location(1)`. Selected when
    /// `LightPlugin2D` is installed.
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
    desc: SpritePipelineDescriptor,
) -> Result<RenderPipeline, GpuError> {
    let label = if desc.lit {
        "acacia.render2d.pipeline_lit"
    } else {
        "acacia.render2d.pipeline"
    };
    let layout = if desc.lit {
        let normal_bgl = normal_bgl.expect("create_sprite_pipeline: lit=true requires normal_bgl");
        gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acacia.render2d.pipeline_layout_lit"),
            bind_group_layouts: &[Some(view_bgl), Some(atlas_bgl), Some(normal_bgl)],
            immediate_size: 0,
        })
    } else {
        gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("acacia.render2d.pipeline_layout"),
            bind_group_layouts: &[Some(view_bgl), Some(atlas_bgl)],
            immediate_size: 0,
        })
    }?;

    let vertex_layouts = [
        quad_vertex_buffer_layout(),
        instance::vertex_buffer_layout(),
    ];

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
    // sprites and matching the spec).
    let normal_target = ColorTargetState {
        format: SPRITE_NORMAL_FORMAT,
        blend: None,
        write_mask: ColorWrites::ALL,
    };

    let lit_targets = [Some(color_target), Some(normal_target)];
    let unlit_targets = [Some(color_target)];
    let targets: &[Option<ColorTargetState>] = if desc.lit {
        &lit_targets
    } else {
        &unlit_targets
    };
    gpu.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some(label),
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
            targets,
            compilation_options: PipelineCompilationOptions::default(),
        }),
        primitive: PrimitiveState {
            topology: PrimitiveTopology::TriangleList,
            ..PrimitiveState::default()
        },
        depth_stencil: sprite_depth_state(desc.depth_format),
        multisample: MultisampleState {
            count: desc.sample_count,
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
    let target = |format| ColorTargetState {
        format,
        blend: Some(BlendState {
            color: constant,
            alpha: constant,
        }),
        write_mask: ColorWrites::ALL,
    };
    let lit_targets = [
        Some(target(color_format)),
        Some(target(SPRITE_NORMAL_FORMAT)),
    ];
    let unlit_targets = [Some(target(color_format))];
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
        depth_stencil: sprite_depth_state(depth_format),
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
    alpha_mode: AlphaMode,
    space: SpriteTargetSpace,
) -> BTreeSet<String> {
    let mut defines = BTreeSet::new();
    match space {
        SpriteTargetSpace::SceneReferred => {
            defines.insert("SCENE_REFERRED_TARGET".to_string());
        }
        SpriteTargetSpace::Display if !color_format.is_srgb() => {
            defines.insert("TARGET_NEEDS_SRGB_ENCODE".to_string());
        }
        SpriteTargetSpace::Display | SpriteTargetSpace::Linear => {}
    }
    if alpha_mode == AlphaMode::Premultiplied {
        defines.insert("PREMULTIPLIED_ALPHA".to_string());
    }
    defines
}
