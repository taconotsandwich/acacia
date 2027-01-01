use acacia_core::Resource;
use acacia_ecs::world::World;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::target_settings::RenderTargetSettings;
use bytemuck::{Pod, Zeroable};

use crate::effect::{BlendMode, RenderConfig, RenderMode};
use crate::geometry::VfxGeometryVertex;

/// Default graph color target name for the billboard pass: the always-imported
/// graph output (the swapchain). A pure-2D pipeline has no
/// `acacia-material` tonemap/composite stage, so there is nothing to read an
/// orphan `"hdr"` texture back to the screen — the billboard pass must write
/// the same presentable target the sprite/tilemap passes do, or particles are
/// never visible. 3D/HDR pipelines opt into the HDR chain via
/// [`AcaciaVfxBillboardFeature::with_target`]`(`[`VFX_HDR_COLOR_TARGET`]`)`.
pub const VFX_COLOR_TARGET: &str = acacia_render::FRAME_TARGET_GRAPH_OUTPUT;

/// The 3D HDR color target produced/consumed by `acacia-material`'s forward +
/// tonemap chain. Pass to [`AcaciaVfxBillboardFeature::with_target`] when the
/// billboard pass should composite into the HDR scene (particles drawn after
/// opaque geometry, before tonemap) rather than directly to the swapchain.
#[cfg(test)]
pub const VFX_HDR_COLOR_TARGET: &str = "hdr";

/// Graph depth target the billboard pass depth-tests against. Matches the
/// shared `"depth"` resource the 3D geometry passes write.
pub const VFX_DEPTH_TARGET: &str = "depth";

/// Resource recording the graph color target the [`AcaciaVfxBillboardFeature`] writes
/// this frame, so the cached-resource lazy-init builds the billboard pipeline
/// with the *matching* color format. The pipeline's color-target format must
/// equal the pass attachment's format or wgpu rejects the draw; the feature and
/// the lazy-init must therefore agree on the target. `VfxRenderPlugin` inserts
/// this alongside the feature (both default to the swapchain output).
#[derive(Clone, Debug)]
pub struct VfxBillboardTarget {
    /// Graph resource name the billboard color attachment writes into.
    pub target: std::borrow::Cow<'static, str>,
}

impl Default for VfxBillboardTarget {
    fn default() -> Self {
        Self {
            target: VFX_COLOR_TARGET.into(),
        }
    }
}

impl VfxBillboardTarget {
    /// Record `target` as the billboard color target.
    pub fn new(target: impl Into<std::borrow::Cow<'static, str>>) -> Self {
        Self { target: target.into() }
    }
}

impl Resource for VfxBillboardTarget {}

/// Color format for the billboard pipeline / pass given the configured color
/// `target`. When the target is the graph output (swapchain) the format is the
/// active [`FrameTarget`](acacia_render::FrameTarget)'s presentable format
/// (falling back to `hdr_format` in headless builds with no swapchain yet);
/// any other target (e.g. [`VFX_HDR_COLOR_TARGET`]) is an offscreen HDR
/// attachment and uses `hdr_format`. Mirrors the format selection in
/// `acacia_render2d`'s render feature + lazy-init so the cached pipeline always
/// matches the attachment it draws into.
pub(crate) fn billboard_color_format(world: &World, target: &str) -> acacia_rhi::TextureFormat {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
        let camera_format = world
            .get_resource::<acacia_render::CurrentRenderCamera>()
            .and_then(|camera| camera.target_texture)
            .and_then(|bits| {
                let handle: acacia_rhi::Handle<acacia_gpu::RuntimeRenderTextureEntry> =
                    acacia_rhi::Handle::from_bits(bits).unwrap_or(acacia_rhi::Handle::PLACEHOLDER);
                world
                    .get_resource::<acacia_gpu::RuntimeRenderTextureRegistry>()?
                    .get(handle)
                    .map(|target| acacia_gpu::engine::texture_format_to_rhi(target.format))
            });
        camera_format
            .or_else(|| world.get_resource::<acacia_render::FrameTarget>().map(|ft| ft.format))
            .unwrap_or(settings.hdr_format)
    } else {
        settings.hdr_format
    }
}

// ---------------------------------------------------------------------------
// View uniform (GPU layout)
// ---------------------------------------------------------------------------

/// GPU view uniform: the active camera's view-projection plus its world-space
/// basis vectors (for billboard expansion) and a reserved params vector.
///
/// Layout must match `struct ViewUniform` in `shaders/vfx/draw_common.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct VfxViewUniform {
    /// Column-major view-projection matrix.
    pub view_projection: [[f32; 4]; 4],
    /// Camera3D world-space right vector (`.xyz`; `.w` padding).
    pub camera_right: [f32; 4],
    /// Camera3D world-space up vector (`.xyz`; `.w` padding).
    pub camera_up: [f32; 4],
    /// Reserved, written as zero. Per-emitter draw settings live in
    /// `VfxDrawUniform`; the field stays so the GPU billboard, which binds
    /// this same uniform, keeps its layout.
    pub params: [f32; 4],
}

const _: () = assert!(
    std::mem::size_of::<VfxViewUniform>() == 64 + 16 + 16 + 16,
    "VfxViewUniform layout must match the WGSL ViewUniform"
);

/// One emitter's draw settings, bound at `@group(2)` through a dynamic
/// offset into the per-frame ring in [`VfxRenderResources`].
///
/// Layout must match `struct DrawUniform` in `shaders/vfx/draw_common.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Pod, Zeroable)]
pub(crate) struct VfxDrawUniform {
    /// `x` = stretch length scale, `y` = stretch velocity scale, `z` = `1`
    /// for a stretched billboard (`0` otherwise), `w` reserved.
    pub stretch: [f32; 4],
}

const _: () = assert!(
    std::mem::size_of::<VfxDrawUniform>() == 16,
    "VfxDrawUniform layout must match the WGSL DrawUniform"
);

impl VfxDrawUniform {
    /// The draw settings an effect's render config asks for.
    pub(crate) fn for_render(render: &RenderConfig) -> Self {
        let stretched = render.mode == RenderMode::StretchedBillboard;
        let finite = |value: f32| {
            if value.is_finite() { value.max(0.0) } else { 0.0 }
        };
        Self {
            stretch: [
                finite(render.stretch.length_scale),
                finite(render.stretch.velocity_scale),
                if stretched { 1.0 } else { 0.0 },
                0.0,
            ],
        }
    }
}

// ---------------------------------------------------------------------------
// Unit quad
// ---------------------------------------------------------------------------

/// One vertex of the shared unit quad. Slot-0 input for the shader:
/// `@location(0) corner: vec2<f32>, @location(1) uv: vec2<f32>`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct VfxQuadVertex {
    pub corner: [f32; 2],
    pub uv: [f32; 2],
}

/// The four corners of the unit quad in `[0, 1]²` with matching UVs. The
/// shader re-centers each corner to `[-0.5, 0.5]` so the billboard is centered
/// on the particle.
pub const UNIT_QUAD_VERTICES: [VfxQuadVertex; 4] = [
    VfxQuadVertex {
        corner: [0.0, 0.0],
        uv: [0.0, 0.0],
    },
    VfxQuadVertex {
        corner: [1.0, 0.0],
        uv: [1.0, 0.0],
    },
    VfxQuadVertex {
        corner: [1.0, 1.0],
        uv: [1.0, 1.0],
    },
    VfxQuadVertex {
        corner: [0.0, 1.0],
        uv: [0.0, 1.0],
    },
];

/// Six indices for two triangles covering the unit quad.
pub const UNIT_QUAD_INDICES: [u16; 6] = [0, 1, 2, 0, 2, 3];

/// Slot-0 layout for the mesh draw pipeline (`VfxGeometryVertex`).
/// `@location(7)` for vertex color leaves slots `0..=1` clean.
pub(crate) fn geometry_vertex_buffer_layout() -> acacia_rhi::VertexBufferLayout {
    const ATTRS: &[acacia_rhi::VertexAttribute] = &[
        acacia_rhi::VertexAttribute {
            format: acacia_rhi::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        },
        acacia_rhi::VertexAttribute {
            format: acacia_rhi::VertexFormat::Float32x2,
            offset: 12,
            shader_location: 1,
        },
        acacia_rhi::VertexAttribute {
            format: acacia_rhi::VertexFormat::Float32x4,
            offset: 20,
            shader_location: 7,
        },
    ];
    acacia_rhi::VertexBufferLayout::new(
        std::mem::size_of::<VfxGeometryVertex>() as u64,
        acacia_rhi::VertexStepMode::Vertex,
        ATTRS.to_vec(),
    )
}

pub(super) fn view_bind_group_layout(gpu: &GpuDevice) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![acacia_rhi::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_rhi::ShaderStages::VERTEX,
            ty: acacia_rhi::BindingType::Buffer {
                ty: acacia_rhi::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }])
        .with_label("acacia.particles.view_bgl"),
    )
}

/// The `@group(2)` layout: one emitter's [`VfxDrawUniform`], selected by a
/// dynamic offset.
pub(super) fn draw_bind_group_layout(gpu: &GpuDevice) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![acacia_rhi::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_rhi::ShaderStages::VERTEX,
            ty: acacia_rhi::BindingType::Buffer {
                ty: acacia_rhi::BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: {
                    let size = std::mem::size_of::<VfxDrawUniform>() as u64;
                    (size > 0).then_some(size)
                },
            },
            count: None,
        }])
        .with_label("acacia.particles.draw_bgl"),
    )
}

/// The particle texture + sampler bind-group layout, `@group(1)` of every
/// particle pipeline (CPU and GPU draws alike), so a bind group cached in
/// [`VfxRenderResources`] binds to any of them.
pub(crate) fn texture_bind_group_layout(gpu: &GpuDevice) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![
            acacia_rhi::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Texture {
                    sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                    view_dimension: acacia_rhi::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            acacia_rhi::BindGroupLayoutEntry {
                binding: 1,
                visibility: acacia_rhi::ShaderStages::FRAGMENT,
                ty: acacia_rhi::BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
                count: None,
            },
        ])
        .with_label("acacia.particles.texture_bgl"),
    )
}

/// The blend modes every CPU particle pipeline is built for, indexed by
/// [`blend_slot`].
pub(super) const BLEND_MODES: [BlendMode; 4] = [
    BlendMode::Alpha,
    BlendMode::Additive,
    BlendMode::Premultiplied,
    BlendMode::Multiply,
];

/// Where `blend`'s pipeline sits in [`BLEND_MODES`].
pub(super) fn blend_slot(blend: BlendMode) -> usize {
    match blend {
        BlendMode::Alpha => 0,
        BlendMode::Additive => 1,
        BlendMode::Premultiplied => 2,
        BlendMode::Multiply => 3,
    }
}

fn blend_component(
    src_factor: acacia_rhi::BlendFactor,
    dst_factor: acacia_rhi::BlendFactor,
) -> acacia_rhi::BlendComponent {
    acacia_rhi::BlendComponent {
        src_factor,
        dst_factor,
        operation: acacia_rhi::BlendOperation::Add,
    }
}

/// The fixed-function blend and the fragment entry point that together give
/// `blend` its documented equation.
///
/// * `Alpha`: `src * a + dst * (1 - a)` over straight alpha.
/// * `Additive`: `src * a + dst`, leaving the destination alpha alone.
/// * `Premultiplied`: `src + dst * (1 - a)`; `fs_premultiplied` premultiplies
///   the tint, the texture is taken as already premultiplied.
/// * `Multiply`: `dst * mix(1, src, a)`; `fs_multiply` outputs `src * a`, so a
///   transparent texel leaves the scene unchanged.
pub(super) fn blend_pipeline_state(blend: BlendMode) -> (acacia_rhi::BlendState, &'static str) {
    use acacia_rhi::BlendFactor::{Dst, One, OneMinusSrcAlpha, SrcAlpha, Zero};
    let (color, alpha, entry) = match blend {
        BlendMode::Alpha => (
            blend_component(SrcAlpha, OneMinusSrcAlpha),
            blend_component(One, OneMinusSrcAlpha),
            "fs_main",
        ),
        BlendMode::Additive => (blend_component(SrcAlpha, One), blend_component(Zero, One), "fs_main"),
        BlendMode::Premultiplied => (
            blend_component(One, OneMinusSrcAlpha),
            blend_component(One, OneMinusSrcAlpha),
            "fs_premultiplied",
        ),
        BlendMode::Multiply => (
            blend_component(Dst, OneMinusSrcAlpha),
            blend_component(Zero, One),
            "fs_multiply",
        ),
    };
    (acacia_rhi::BlendState { color, alpha }, entry)
}

/// The shared format and layout inputs for particle draw pipelines.
#[derive(Clone, Copy)]
pub(super) struct ParticlePipelineInputs<'a> {
    pub(super) view_bgl: &'a acacia_gpu::api::BindGroupLayout,
    pub(super) texture_bgl: &'a acacia_gpu::api::BindGroupLayout,
    pub(super) draw_bgl: &'a acacia_gpu::api::BindGroupLayout,
    pub(super) color_format: acacia_rhi::TextureFormat,
    pub(super) depth_format: acacia_rhi::TextureFormat,
    pub(super) sample_count: u32,
}

/// One particle pipeline's vertex stage.
#[derive(Clone, Copy)]
pub(super) struct ParticleStage<'a> {
    pub(super) label: &'a str,
    pub(super) vertex_entry: &'a str,
    pub(super) buffers: &'a [acacia_rhi::VertexBufferLayout],
}

/// A particle pipeline: `stage` with `blend`'s fragment entry point and
/// blend state, depth-tested without depth writes.
pub(super) fn build_particle_pipeline(
    gpu: &GpuDevice,
    shader: &acacia_gpu::api::ShaderModule,
    inputs: &ParticlePipelineInputs<'_>,
    layout: &acacia_gpu::api::PipelineLayout,
    stage: &ParticleStage<'_>,
    blend: BlendMode,
) -> Result<acacia_gpu::api::RenderPipeline, GpuError> {
    let ParticleStage {
        label,
        vertex_entry,
        buffers,
    } = *stage;
    let ParticlePipelineInputs {
        color_format,
        depth_format,
        sample_count,
        ..
    } = *inputs;
    let (blend_state, fragment_entry) = blend_pipeline_state(blend);

    let color_target = acacia_rhi::ColorTargetState {
        format: color_format,
        blend: Some(blend_state),
        write_mask: acacia_rhi::ColorWrites::ALL,
    };

    gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(layout),
        vertex: acacia_gpu::api::VertexState {
            module: shader,
            entry_point: Some(vertex_entry),
            buffers,
            compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
        },
        fragment: Some(acacia_gpu::api::FragmentState {
            module: shader,
            // Both vertex entry points share the blend mode's fragment stage:
            // every particle draw samples the emitter's texture and
            // modulates by the tint.
            entry_point: Some(fragment_entry),
            targets: &[Some(color_target)],
            compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
        }),
        primitive: acacia_rhi::PrimitiveState {
            topology: acacia_rhi::PrimitiveTopology::TriangleList,
            ..acacia_rhi::PrimitiveState::default()
        },
        // Depth-test against the scene depth but do NOT write depth:
        // transparent particles must not occlude each other or later
        // transparent draws. Mirrors a standard transparent pass.
        depth_stencil: Some(acacia_rhi::DepthStencilState {
            format: depth_format,
            depth_write_enabled: Some(false),
            depth_compare: Some(acacia_core::CompareFunction::LessEqual),
            stencil: acacia_rhi::StencilState::default(),
            bias: acacia_rhi::DepthBiasState::default(),
        }),
        multisample: acacia_rhi::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}
