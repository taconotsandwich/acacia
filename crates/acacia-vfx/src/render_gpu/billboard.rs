// ---------------------------------------------------------------------------
// Cached GPU billboard render pipeline (vertex-pull indirect draw)
// ---------------------------------------------------------------------------

/// GPU billboard authoring source exposed only to the build-time AOT registry.
/// It imports `particle_common.wgsl` for the packed `Particle` struct.
#[cfg(feature = "shader-authoring")]
pub const BILLBOARD_GPU_SHADER_SRC: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/vfx/billboard_gpu.wgsl"));

/// Canonical preprocessor path for the GPU billboard shader. Its sibling-relative
/// `#import "particle_common.wgsl"` resolves against this `vfx/` directory to
/// [`PARTICLE_COMMON_PATH`], the key the shared source is registered under.
#[cfg(feature = "shader-authoring")]
pub const BILLBOARD_GPU_PATH: &str = "vfx/billboard_gpu.wgsl";

/// `@group(1)` layout for the GPU billboard pipeline: the compute-written
/// particle storage (read) + the compacted `alive_indices` list (read), both
/// visible to the **vertex** stage (the vertex-pull path: each instance pulls
/// `particles[alive_indices[instance_index]]`). Metal — the device the render
/// test runs on — supports reading storage buffers in the vertex stage, so no
/// compute-scatter fallback is needed.
fn gpu_billboard_storage_layout(
    gpu: &GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    let storage = |binding: u32| acacia_gpu::api::BindGroupLayoutEntry {
        binding,
        visibility: acacia_gpu::api::ShaderStages::VERTEX,
        ty: acacia_gpu::api::BindingType::Buffer {
            ty: acacia_gpu::api::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("acacia.particles.gpu.billboard_storage_bgl"),
        entries: &[
            storage(0), // particles: array<Particle> (read)
            storage(1), // alive_indices: array<u32> (read)
        ],
    })
}

/// `@group(0)` (view uniform) layout for the GPU billboard pipeline. Byte-for-byte
/// the SAME single-uniform, vertex-visible layout the CPU billboard uses
/// (`render::view_bind_group_layout`), so the pipeline accepts the existing
/// [`VfxViewBuffer`] bind group at draw time — CPU and GPU billboards share ONE
/// camera buffer written once per frame.
fn gpu_billboard_view_layout(
    gpu: &GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("acacia.particles.gpu.billboard_view_bgl"),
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

/// Cached GPU billboard render pipeline + shared unit quad, the draw-side
/// analogue of [`VfxRenderResources`](crate::render::VfxRenderResources) for the
/// GPU indirect path. Created lazily once a `GpuDevice` exists and rebuilt only
/// when the color/depth/sample formats change. The pipeline reads the
/// compute-written particle + `alive_indices` storage buffers in the vertex
/// stage (`billboard_gpu.wgsl`) and is driven by `draw_indexed_indirect`.
///
/// COMPILE-VERIFIED ONLY in production (pipeline creation needs a device);
/// HARDWARE-VERIFIED by `tests/gpu_render.rs` on a real adapter.
pub struct VfxGpuBillboardPipeline {
    /// The vertex-pull billboard render pipeline.
    pub pipeline: acacia_gpu::api::RenderPipeline,
    /// `@group(0)` view-uniform layout (matches the CPU billboard's so the
    /// shared [`VfxViewBuffer`] bind group binds here).
    pub view_layout: acacia_gpu::api::BindGroupLayout,
    /// `@group(1)` storage layout (particles + alive_indices, both read in the
    /// vertex stage). Used to build each emitter's bind group at draw time.
    pub storage_layout: acacia_gpu::api::BindGroupLayout,
    /// `@group(2)` texture + sampler layout. Built by the CPU billboard's own
    /// [`texture_bind_group_layout`](crate::render), so the per-texture bind
    /// groups cached in [`VfxRenderResources`](crate::render::VfxRenderResources)
    /// bind here unchanged and the two backends share one texture cache.
    pub texture_layout: acacia_gpu::api::BindGroupLayout,
    /// Unit quad vertex buffer (slot 0): the same corner+uv mesh the CPU
    /// billboard uses; only the instance data moved to a storage pull.
    pub quad_vertex_buffer: acacia_gpu::api::Buffer,
    /// Unit quad index buffer (6 × u16).
    pub quad_index_buffer: acacia_gpu::api::Buffer,
    /// Color format the pipeline was built against.
    color_format: acacia_gpu::api::TextureFormat,
    /// Depth format the pipeline was built against.
    depth_format: acacia_gpu::api::TextureFormat,
    /// MSAA sample count the pipeline was built against.
    sample_count: u32,
}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for VfxGpuBillboardPipeline {}
#[cfg(target_arch = "wasm32")]
unsafe impl Sync for VfxGpuBillboardPipeline {}

impl Resource for VfxGpuBillboardPipeline {}

impl VfxGpuBillboardPipeline {
    /// Build the cached GPU billboard pipeline against the given formats /
    /// sample count, mirroring the CPU `create_billboard_pipeline`: same vertex
    /// layout for slot 0, same straight-alpha blend, same depth-test-no-write
    /// state. The fragment color target uses `color_format`; the depth-stencil
    /// uses `depth_format`. COMPILE-VERIFIED ONLY (needs a device).
    pub fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        color_format: acacia_gpu::api::TextureFormat,
        depth_format: acacia_gpu::api::TextureFormat,
        sample_count: u32,
    ) -> Result<Self, ShaderError> {
        let shader = compile_billboard_gpu_shader(gpu, shaders)?;
        let view_layout = gpu_billboard_view_layout(gpu)?;
        let storage_layout = gpu_billboard_storage_layout(gpu)?;
        let texture_layout = texture_bind_group_layout(gpu)?;
        let pipeline = create_gpu_billboard_pipeline(
            gpu,
            &shader,
            &view_layout,
            &storage_layout,
            &texture_layout,
            color_format,
            depth_format,
            sample_count,
        )?;

        let quad_vertex_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("acacia.particles.gpu.unit_quad_vb"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_VERTICES),
            usage: acacia_gpu::api::BufferUsages::VERTEX,
        })?;
        let quad_index_buffer = gpu.create_buffer_init(&acacia_gpu::api::BufferInitDescriptor {
            label: Some("acacia.particles.gpu.unit_quad_ib"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_INDICES),
            usage: acacia_gpu::api::BufferUsages::INDEX,
        })?;

        Ok(Self {
            pipeline,
            view_layout,
            storage_layout,
            texture_layout,
            quad_vertex_buffer,
            quad_index_buffer,
            color_format,
            depth_format,
            sample_count,
        })
    }

    /// True if the cached pipeline still matches the requested formats / sample
    /// count. The lazy-init system rebuilds when this is false.
    pub fn matches(
        &self,
        color_format: acacia_gpu::api::TextureFormat,
        depth_format: acacia_gpu::api::TextureFormat,
        sample_count: u32,
    ) -> bool {
        self.color_format == color_format
            && self.depth_format == depth_format
            && self.sample_count == sample_count
    }
}

/// Resolve the baked GPU billboard package and create its backend module.
fn compile_billboard_gpu_shader(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
) -> Result<acacia_gpu::api::ShaderModule, ShaderError> {
    compile_kernel(
        gpu,
        shaders,
        "vfx_billboard_gpu",
        BTreeSet::new(),
        "vfx/billboard_gpu.wgsl",
    )
}

/// Straight (non-premultiplied) alpha blend, identical to the CPU
/// `render::particle_blend_state`, so GPU billboards composite the same way.
fn gpu_billboard_blend_state() -> acacia_gpu::api::BlendState {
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

/// Create the GPU billboard render pipeline. The vertex stage binds the unit
/// quad at slot 0 (no slot-1 instance buffer — instance data is pulled from the
/// `@group(1)` storage buffers); the fragment stage samples the emitter's
/// particle texture from `@group(2)`; depth is tested but not written
/// (transparent pass), matching the CPU billboard exactly.
#[allow(clippy::too_many_arguments)]
fn create_gpu_billboard_pipeline(
    gpu: &GpuDevice,
    shader: &acacia_gpu::api::ShaderModule,
    view_layout: &acacia_gpu::api::BindGroupLayout,
    storage_layout: &acacia_gpu::api::BindGroupLayout,
    texture_layout: &acacia_gpu::api::BindGroupLayout,
    color_format: acacia_gpu::api::TextureFormat,
    depth_format: acacia_gpu::api::TextureFormat,
    sample_count: u32,
) -> Result<acacia_gpu::api::RenderPipeline, GpuError> {
    let layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
        label: Some("acacia.particles.gpu.billboard.pipeline_layout"),
        bind_group_layouts: &[Some(view_layout), Some(storage_layout), Some(texture_layout)],
        immediate_size: 0,
    })?;

    // Only slot 0 (the unit quad). The instance data is pulled from storage via
    // `@builtin(instance_index)`, so there is no slot-1 vertex buffer.
    let vertex_layouts = [quad_vertex_buffer_layout()];

    let color_target = acacia_gpu::api::ColorTargetState {
        format: color_format,
        blend: Some(gpu_billboard_blend_state()),
        write_mask: acacia_gpu::api::ColorWrites::ALL,
    };

    gpu.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
        label: Some("acacia.particles.gpu.billboard.pipeline"),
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
        // Depth-test against the scene depth but do NOT write depth: transparent
        // particles must not occlude later transparent draws. Mirrors the CPU
        // billboard pass verbatim.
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

/// `PreRender`: build (or rebuild on format change) [`VfxGpuBillboardPipeline`].
/// Silent no-op without a `GpuDevice`. Mirrors
/// [`prepare_vfx_render_resources_system`](crate::render::prepare_vfx_render_resources_system):
/// the cached pipeline's color/depth/sample formats must match the pass
/// attachment the feature draws into, so both derive them the same way.
pub fn prepare_gpu_billboard_pipeline_system(world: &mut World) {
    let (color_format, depth_format, sample_count) = billboard_target_formats(world);

    if let Some(existing) = world.get_resource::<VfxGpuBillboardPipeline>() {
        if existing.matches(color_format, depth_format, sample_count) {
            return;
        }
    }
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let Some(shaders) = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| Arc::clone(cache.library()))
    else {
        return;
    };
    match VfxGpuBillboardPipeline::new(
        &gpu,
        &shaders,
        color_format,
        depth_format,
        sample_count,
    ) {
        Ok(pipeline) => world.insert_resource(pipeline),
        Err(error) => tracing::error!(%error, "failed to initialize VFX GPU billboard pipeline"),
    }
}

/// Color/depth/sample formats for the GPU billboard pipeline, selected exactly
/// like the CPU billboard's `render::target_formats`: the color format follows
/// the configured [`VfxBillboardTarget`] (default: the swapchain graph output)
/// via [`billboard_color_format`] so the cached pipeline matches the pass
/// attachment; depth + sample count come from [`RenderTargetSettings`].
fn billboard_target_formats(world: &World) -> (acacia_gpu::api::TextureFormat, acacia_gpu::api::TextureFormat, u32) {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    let target = world
        .get_resource::<VfxBillboardTarget>()
        .map(|t| t.target.clone())
        .unwrap_or_else(|| VFX_COLOR_TARGET.into());
    (
        billboard_color_format(world, &target),
        settings.depth_format,
        settings.sample_count(),
    )
}

// ---------------------------------------------------------------------------
// GPU indirect render feature
// ---------------------------------------------------------------------------

/// Selected color/depth formats for the GPU particle pass (matches the CPU
/// billboard targets so the two backends composite into the same HDR chain).
fn target_formats(world: &World) -> (acacia_gpu::api::TextureFormat, acacia_gpu::api::TextureFormat) {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .map(|settings| *settings)
        .unwrap_or_default();
    (settings.hdr_format, settings.depth_format)
}
