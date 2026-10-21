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
#[cfg(test)]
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
pub(crate) fn billboard_color_format(
    world: &World,
    target: &str,
) -> acacia_gpu::api::TextureFormat {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    if target == acacia_render::FRAME_TARGET_GRAPH_OUTPUT {
        let camera_format = world.get_resource::<acacia_render::CurrentRenderCamera>()
            .and_then(|camera| camera.target_texture)
            .and_then(|bits| {
                // SAFETY: the camera names a slot; the registry checks its generation.
                let handle: acacia_gpu::Handle<acacia_gpu::RenderTexture> = unsafe { acacia_gpu::Handle::from_bits(bits) };
                world.get_resource::<acacia_gpu::RenderTextureRegistry>()?
                    .get(handle).map(|target| target.format.color_format())
            });
        camera_format.or_else(|| world.get_resource::<acacia_render::FrameTarget>().map(|ft| ft.format))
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
    /// Reserved, written as zero. Per-emitter draw settings live in
    /// [`VfxDrawUniform`]; the field stays so the GPU billboard, which binds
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
/// Layout must match `struct DrawUniform` in `shaders/vfx/billboard.wgsl`.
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
            if value.is_finite() {
                value.max(0.0)
            } else {
                0.0
            }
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
    velocity: [0.0, 0.0, 0.0],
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
    Ok(
        gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("acacia.particles.billboard.shader"),
            package: &package,
        })?,
    )
}

fn view_bind_group_layout(gpu: &GpuDevice) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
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

/// The `@group(2)` layout: one emitter's [`VfxDrawUniform`], selected by a
/// dynamic offset.
fn draw_bind_group_layout(gpu: &GpuDevice) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("acacia.particles.draw_bgl"),
        entries: &[acacia_gpu::api::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_gpu::api::ShaderStages::VERTEX,
            ty: acacia_gpu::api::BindingType::Buffer {
                ty: acacia_gpu::api::BufferBindingType::Uniform,
                has_dynamic_offset: true,
                min_binding_size: acacia_gpu::api::BufferSize::new(
                    std::mem::size_of::<VfxDrawUniform>() as u64,
                ),
            },
            count: None,
        }],
    })
}

/// The particle texture + sampler bind-group layout, `@group(1)` of every
/// particle pipeline (CPU and GPU draws alike), so a bind group cached in
/// [`VfxRenderResources`] binds to any of them.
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
                ty: acacia_gpu::api::BindingType::Sampler(
                    acacia_gpu::api::SamplerBindingType::Filtering,
                ),
                count: None,
            },
        ],
    })
}

/// The blend modes every CPU particle pipeline is built for, indexed by
/// [`blend_slot`].
const BLEND_MODES: [BlendMode; 4] = [
    BlendMode::Alpha,
    BlendMode::Additive,
    BlendMode::Premultiplied,
    BlendMode::Multiply,
];

/// Where `blend`'s pipeline sits in [`BLEND_MODES`].
fn blend_slot(blend: BlendMode) -> usize {
    match blend {
        BlendMode::Alpha => 0,
        BlendMode::Additive => 1,
        BlendMode::Premultiplied => 2,
        BlendMode::Multiply => 3,
    }
}

fn blend_component(
    src_factor: acacia_gpu::api::BlendFactor,
    dst_factor: acacia_gpu::api::BlendFactor,
) -> acacia_gpu::api::BlendComponent {
    acacia_gpu::api::BlendComponent {
        src_factor,
        dst_factor,
        operation: acacia_gpu::api::BlendOperation::Add,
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
fn blend_pipeline_state(blend: BlendMode) -> (acacia_gpu::api::BlendState, &'static str) {
    use acacia_gpu::api::BlendFactor::{Dst, One, OneMinusSrcAlpha, SrcAlpha, Zero};
    let (color, alpha, entry) = match blend {
        BlendMode::Alpha => (
            blend_component(SrcAlpha, OneMinusSrcAlpha),
            blend_component(One, OneMinusSrcAlpha),
            "fs_main",
        ),
        BlendMode::Additive => (
            blend_component(SrcAlpha, One),
            blend_component(Zero, One),
            "fs_main",
        ),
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
    (acacia_gpu::api::BlendState { color, alpha }, entry)
}

/// The vertex stream a CPU particle pipeline draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PipelineShape {
    /// The shared unit quad at slot 0, one instance per particle at slot 1,
    /// expanded by `vs_main`.
    Billboard,
    /// A [`VfxGeometryVertex`] stream at slot 0 and the same per-instance
    /// layout at slot 1, placed by `vs_geometry`. Serves both trail ribbons
    /// (one identity instance) and mesh instancing (one instance per
    /// particle); the two differ only in the buffers the draw binds.
    Geometry,
}

/// The shared inputs every CPU particle pipeline is built against: one shader
/// module (the billboard WGSL carries both vertex entry points and every
/// fragment entry point), the three bind-group layouts, and the attachment
/// formats.
#[derive(Clone, Copy)]
struct ParticlePipelineInputs<'a> {
    shader: &'a acacia_gpu::api::ShaderModule,
    view_bgl: &'a acacia_gpu::api::BindGroupLayout,
    texture_bgl: &'a acacia_gpu::api::BindGroupLayout,
    draw_bgl: &'a acacia_gpu::api::BindGroupLayout,
    color_format: acacia_gpu::api::TextureFormat,
    depth_format: acacia_gpu::api::TextureFormat,
    sample_count: u32,
}

/// Every CPU particle pipeline: each [`PipelineShape`] built once per blend
/// mode, eagerly, so switching an effect's blend never stalls a frame.
struct ParticlePipelines {
    billboard: Vec<acacia_gpu::api::RenderPipeline>,
    geometry: Vec<acacia_gpu::api::RenderPipeline>,
}

impl ParticlePipelines {
    fn new(gpu: &GpuDevice, inputs: &ParticlePipelineInputs<'_>) -> Result<Self, GpuError> {
        let layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some("acacia.particles.pipeline_layout"),
            bind_group_layouts: &[
                Some(inputs.view_bgl),
                Some(inputs.texture_bgl),
                Some(inputs.draw_bgl),
            ],
            immediate_size: 0,
        })?;
        let build = |shape: PipelineShape| {
            BLEND_MODES
                .iter()
                .map(|blend| create_particle_pipeline(gpu, inputs, &layout, shape, *blend))
                .collect::<Result<Vec<_>, _>>()
        };
        Ok(Self {
            billboard: build(PipelineShape::Billboard)?,
            geometry: build(PipelineShape::Geometry)?,
        })
    }

    /// The pipeline drawing `shape` with `blend`.
    fn get(&self, shape: PipelineShape, blend: BlendMode) -> &acacia_gpu::api::RenderPipeline {
        let pipelines = match shape {
            PipelineShape::Billboard => &self.billboard,
            PipelineShape::Geometry => &self.geometry,
        };
        &pipelines[blend_slot(blend)]
    }
}

fn create_particle_pipeline(
    gpu: &GpuDevice,
    inputs: &ParticlePipelineInputs<'_>,
    layout: &acacia_gpu::api::PipelineLayout,
    shape: PipelineShape,
    blend: BlendMode,
) -> Result<acacia_gpu::api::RenderPipeline, GpuError> {
    let (label, vertex_entry, slot0) = match shape {
        PipelineShape::Billboard => (
            "acacia.particles.billboard",
            "vs_main",
            quad_vertex_buffer_layout(),
        ),
        PipelineShape::Geometry => (
            "acacia.particles.geometry",
            "vs_geometry",
            geometry_vertex_buffer_layout(),
        ),
    };
    let vertex_layouts = [slot0, instance::vertex_buffer_layout()];
    let stage = ParticleStage {
        label,
        vertex_entry,
        buffers: &vertex_layouts,
    };
    build_particle_pipeline(gpu, inputs, layout, &stage, blend)
}

/// One particle pipeline's vertex stage.
#[derive(Clone, Copy)]
struct ParticleStage<'a> {
    label: &'a str,
    vertex_entry: &'a str,
    buffers: &'a [acacia_gpu::api::VertexBufferLayout<'a>],
}

/// A particle pipeline: `stage` with `blend`'s fragment entry point and
/// blend state, depth-tested without depth writes.
fn build_particle_pipeline(
    gpu: &GpuDevice,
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
        shader,
        color_format,
        depth_format,
        sample_count,
        ..
    } = *inputs;
    let (blend_state, fragment_entry) = blend_pipeline_state(blend);

    let color_target = acacia_gpu::api::ColorTargetState {
        format: color_format,
        blend: Some(blend_state),
        write_mask: acacia_gpu::api::ColorWrites::ALL,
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
