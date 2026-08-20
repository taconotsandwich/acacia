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
        .map(|settings| *settings)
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

/// The single instance a trail ribbon draw binds at slot 1.
///
/// [`build_trail_geometry`](crate::geometry::build_trail_geometry) emits ribbon
/// vertices already in world space with the taper baked into the vertex color,
/// so the vertex stage must place them unchanged: no offset, unit scale, no
/// rotation, and an all-white tint that leaves the vertex color alone.
pub const IDENTITY_INSTANCE: ParticleInstance3D = ParticleInstance3D {
    position: [0.0, 0.0, 0.0],
    size: 1.0,
    color: instance::DEFAULT_PARTICLE_COLOR,
    rotation: 0.0,
    uv_rect: instance::FULL_UV_RECT,
};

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

/// Slot-0 layout for the geometry pipeline: the CPU-built
/// [`VfxGeometryVertex`] stream shared by trail ribbons and instanced meshes.
/// `@location(7)` for the vertex color keeps clear of the `2..=6` block the
/// per-instance layout occupies at slot 1.
pub(crate) fn geometry_vertex_buffer_layout() -> acacia_gpu::api::VertexBufferLayout<'static> {
    const ATTRS: &[acacia_gpu::api::VertexAttribute] = &[
        acacia_gpu::api::VertexAttribute {
            format: acacia_gpu::api::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        },
        acacia_gpu::api::VertexAttribute {
            format: acacia_gpu::api::VertexFormat::Float32x2,
            offset: 12,
            shader_location: 1,
        },
        acacia_gpu::api::VertexAttribute {
            format: acacia_gpu::api::VertexFormat::Float32x4,
            offset: 20,
            shader_location: 7,
        },
    ];
    acacia_gpu::api::VertexBufferLayout {
        array_stride: std::mem::size_of::<VfxGeometryVertex>() as u64,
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

/// The shared inputs both CPU particle pipelines are built against: one shader
/// module (the billboard WGSL carries both vertex entry points), the two
/// bind-group layouts, and the attachment formats.
#[derive(Clone, Copy)]
struct ParticlePipelineInputs<'a> {
    shader: &'a acacia_gpu::api::ShaderModule,
    view_bgl: &'a acacia_gpu::api::BindGroupLayout,
    texture_bgl: &'a acacia_gpu::api::BindGroupLayout,
    color_format: acacia_gpu::api::TextureFormat,
    depth_format: acacia_gpu::api::TextureFormat,
    sample_count: u32,
}

/// The camera-facing billboard pipeline: unit quad at slot 0, one instance per
/// particle at slot 1, expanded by `vs_main`.
fn create_billboard_pipeline(
    gpu: &GpuDevice,
    inputs: &ParticlePipelineInputs<'_>,
) -> Result<acacia_gpu::api::RenderPipeline, GpuError> {
    create_particle_pipeline(
        gpu,
        inputs,
        "acacia.particles.billboard",
        "vs_main",
        &[quad_vertex_buffer_layout(), instance::vertex_buffer_layout()],
    )
}

/// The CPU-built geometry pipeline: a [`VfxGeometryVertex`] stream at slot 0,
/// the same per-instance layout at slot 1, placed by `vs_geometry`. Serves
/// both trail ribbons (one identity instance) and mesh instancing (one instance
/// per particle) — the two differ only in the buffers the draw binds.
fn create_geometry_pipeline(
    gpu: &GpuDevice,
    inputs: &ParticlePipelineInputs<'_>,
) -> Result<acacia_gpu::api::RenderPipeline, GpuError> {
    create_particle_pipeline(
        gpu,
        inputs,
        "acacia.particles.geometry",
        "vs_geometry",
        &[
            geometry_vertex_buffer_layout(),
            instance::vertex_buffer_layout(),
        ],
    )
}

fn create_particle_pipeline(
    gpu: &GpuDevice,
    inputs: &ParticlePipelineInputs<'_>,
    label: &str,
    vertex_entry: &str,
    vertex_layouts: &[acacia_gpu::api::VertexBufferLayout<'_>],
) -> Result<acacia_gpu::api::RenderPipeline, GpuError> {
    let ParticlePipelineInputs {
        shader,
        view_bgl,
        texture_bgl,
        color_format,
        depth_format,
        sample_count,
    } = *inputs;
    let layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(view_bgl), Some(texture_bgl)],
        immediate_size: 0,
    })?;

    let color_target = acacia_gpu::api::ColorTargetState {
        format: color_format,
        blend: Some(particle_blend_state()),
        write_mask: acacia_gpu::api::ColorWrites::ALL,
    };

    gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        vertex: acacia_gpu::api::VertexState {
            module: shader,
            entry_point: Some(vertex_entry),
            buffers: vertex_layouts,
            compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
        },
        fragment: Some(acacia_gpu::api::FragmentState {
            module: shader,
            // One fragment stage for both vertex entry points: every particle
            // draw samples the emitter's texture and modulates by the tint.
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
