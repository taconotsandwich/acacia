/// Default graph color target name for the billboard pass: the always-imported
/// graph output (the swapchain). A pure-2D pipeline has no
/// `acacia-material` tonemap/composite stage, so there is nothing to read an
/// orphan `"hdr"` texture back to the screen — the billboard pass must write
/// the same presentable target the sprite/tilemap passes do, or particles are
/// never visible. 3D/HDR pipelines opt into the HDR chain via
/// [`VfxBillboardFeature::with_target`]`(`[`VFX_HDR_COLOR_TARGET`]`)`.
pub const VFX_COLOR_TARGET: &str = acacia_render::FRAME_TARGET_GRAPH_OUTPUT;

/// The 3D HDR color target produced/consumed by `acacia-material`'s forward +
/// tonemap chain. Pass to [`VfxBillboardFeature::with_target`] when the
/// billboard pass should composite into the HDR scene (particles drawn after
/// opaque geometry, before tonemap) rather than directly to the swapchain.
pub const VFX_HDR_COLOR_TARGET: &str = "hdr";

/// Graph depth target the billboard pass depth-tests against. Matches the
/// shared `"depth"` resource the 3D geometry passes write.
pub const VFX_DEPTH_TARGET: &str = "depth";

/// Resource recording the graph color target the [`VfxBillboardFeature`] writes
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
        Self {
            target: target.into(),
        }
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
pub(crate) fn billboard_color_format(world: &World, target: &str) -> acacia_gpu::api::TextureFormat {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .copied()
        .unwrap_or_default();
    if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
        world
            .get_resource::<acacia_render::FrameTarget>()
            .map(|ft| ft.format)
            .unwrap_or(settings.hdr_format)
    } else {
        settings.hdr_format
    }
}

// ---------------------------------------------------------------------------
// View uniform (GPU layout)
// ---------------------------------------------------------------------------

/// GPU view uniform: the active camera's view-projection plus its world-space
/// basis vectors (for billboard expansion) and a small params vector.
///
/// Layout must match `struct ViewUniform` in `shaders/vfx/billboard.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct VfxViewUniform {
    /// Column-major view-projection matrix.
    pub view_projection: [[f32; 4]; 4],
    /// Camera3D world-space right vector (`.xyz`; `.w` padding).
    pub camera_right: [f32; 4],
    /// Camera3D world-space up vector (`.xyz`; `.w` padding).
    pub camera_up: [f32; 4],
    /// `x` = stretch factor for StretchedBillboard (0 = plain billboard).
    /// `y`/`z`/`w` reserved.
    pub params: [f32; 4],
}

const _: () = assert!(
    std::mem::size_of::<VfxViewUniform>() == 64 + 16 + 16 + 16,
    "VfxViewUniform layout must match the WGSL ViewUniform"
);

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

pub(crate) fn quad_vertex_buffer_layout() -> acacia_gpu::api::VertexBufferLayout<'static> {
    const ATTRS: &[acacia_gpu::api::VertexAttribute] = &[
        acacia_gpu::api::VertexAttribute {
            format: acacia_gpu::api::VertexFormat::Float32x2,
            offset: 0,
            shader_location: 0,
        },
        acacia_gpu::api::VertexAttribute {
            format: acacia_gpu::api::VertexFormat::Float32x2,
            offset: 8,
            shader_location: 1,
        },
    ];
    acacia_gpu::api::VertexBufferLayout {
        array_stride: std::mem::size_of::<VfxQuadVertex>() as u64,
        step_mode: acacia_gpu::api::VertexStepMode::Vertex,
        attributes: ATTRS,
    }
}

// ---------------------------------------------------------------------------
// Pipeline construction
// ---------------------------------------------------------------------------

/// Billboard authoring source exposed only to the build-time AOT registry.
#[cfg(feature = "shader-authoring")]
pub const BILLBOARD_SHADER_SRC: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/vfx/billboard.wgsl"));

fn compile_billboard_shader(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
) -> Result<acacia_gpu::api::ShaderModule, ShaderError> {
    let package = shaders
        .package(&VariantKey::new("vfx_billboard", BTreeSet::new()))?
        .clone();
    Ok(gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
        label: Some("acacia.particles.billboard.shader"),
        package: &package,
    })?)
}

fn view_bind_group_layout(
    gpu: &GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("acacia.particles.view_bgl"),
        entries: &[acacia_gpu::api::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_gpu::api::ShaderStages::VERTEX,
            ty: acacia_gpu::api::BindingType::Buffer {
                ty: acacia_gpu::api::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// The particle texture + sampler bind-group layout: `@group(1)` for the CPU
/// billboard pipeline and `@group(2)` for the GPU indirect one, which builds it
/// from this same function so a bind group cached in [`VfxRenderResources`]
/// binds to either pipeline.
pub(crate) fn texture_bind_group_layout(
    gpu: &GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("acacia.particles.texture_bgl"),
        entries: &[
            acacia_gpu::api::BindGroupLayoutEntry {
                binding: 0,
                visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                ty: acacia_gpu::api::BindingType::Texture {
                    sample_type: acacia_gpu::api::TextureSampleType::Float { filterable: true },
                    view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            acacia_gpu::api::BindGroupLayoutEntry {
                binding: 1,
                visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
                ty: acacia_gpu::api::BindingType::Sampler(acacia_gpu::api::SamplerBindingType::Filtering),
                count: None,
            },
        ],
    })
}

/// Alpha-blend state for particles. Straight (non-premultiplied) alpha:
/// `(SrcAlpha, OneMinusSrcAlpha)`, the standard transparent blend. The shader
/// emits straight RGB + alpha. (Additive blending is a follow-up driven by the
/// effect's blend mode; this commit uses the alpha-over default, which is
/// correct for the common case and matches sprite's straight-alpha path.)
fn particle_blend_state() -> acacia_gpu::api::BlendState {
    acacia_gpu::api::BlendState {
        color: acacia_gpu::api::BlendComponent {
            src_factor: acacia_gpu::api::BlendFactor::SrcAlpha,
            dst_factor: acacia_gpu::api::BlendFactor::OneMinusSrcAlpha,
            operation: acacia_gpu::api::BlendOperation::Add,
        },
        alpha: acacia_gpu::api::BlendComponent {
            src_factor: acacia_gpu::api::BlendFactor::One,
            dst_factor: acacia_gpu::api::BlendFactor::OneMinusSrcAlpha,
            operation: acacia_gpu::api::BlendOperation::Add,
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn create_billboard_pipeline(
    gpu: &GpuDevice,
    shader: &acacia_gpu::api::ShaderModule,
    view_bgl: &acacia_gpu::api::BindGroupLayout,
    texture_bgl: &acacia_gpu::api::BindGroupLayout,
    color_format: acacia_gpu::api::TextureFormat,
    depth_format: acacia_gpu::api::TextureFormat,
    sample_count: u32,
) -> Result<acacia_gpu::api::RenderPipeline, GpuError> {
    let layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
        label: Some("acacia.particles.billboard.pipeline_layout"),
        bind_group_layouts: &[Some(view_bgl), Some(texture_bgl)],
        immediate_size: 0,
    })?;

    let vertex_layouts = [
        quad_vertex_buffer_layout(),
        instance::vertex_buffer_layout(),
    ];

    let color_target = acacia_gpu::api::ColorTargetState {
        format: color_format,
        blend: Some(particle_blend_state()),
        write_mask: acacia_gpu::api::ColorWrites::ALL,
    };

    gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
        label: Some("acacia.particles.billboard.pipeline"),
        layout: Some(&layout),
        vertex: acacia_gpu::api::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &vertex_layouts,
            compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
        },
        fragment: Some(acacia_gpu::api::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(color_target)],
            compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
        }),
        primitive: acacia_gpu::api::PrimitiveState {
            topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
            ..acacia_gpu::api::PrimitiveState::default()
        },
        // Depth-test against the scene depth but do NOT write depth:
        // transparent particles must not occlude each other or later
        // transparent draws. Mirrors a standard transparent pass.
        depth_stencil: Some(acacia_gpu::api::DepthStencilState {
            format: depth_format,
            depth_write_enabled: Some(false),
            depth_compare: Some(acacia_gpu::api::CompareFunction::LessEqual),
            stencil: acacia_gpu::api::StencilState::default(),
            bias: acacia_gpu::api::DepthBiasState::default(),
        }),
        multisample: acacia_gpu::api::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview_mask: None,
        cache: None,
    })
}
