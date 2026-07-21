// ---------------------------------------------------------------------------
// Cached GPU billboard render pipeline (vertex-pull indirect draw)
// ---------------------------------------------------------------------------

/// GPU billboard shader source, embedded at compile time (like the CPU
/// `BILLBOARD_SHADER_SRC` and the compute kernels) so the pipeline builds
/// without filesystem access. It `#import`s `particle_common.wgsl` for the
/// packed `Particle` struct, so it is preprocessed through the same
/// [`acacia_shader::preprocess`] path the compute kernels use.
pub const BILLBOARD_GPU_SHADER_SRC: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/vfx/billboard_gpu.wgsl"));

/// Canonical preprocessor path for the GPU billboard shader. Its sibling-relative
/// `#import "particle_common.wgsl"` resolves against this `vfx/` directory to
/// [`PARTICLE_COMMON_PATH`], the key the shared source is registered under.
pub const BILLBOARD_GPU_PATH: &str = "vfx/billboard_gpu.wgsl";

/// `@group(1)` layout for the GPU billboard pipeline: the compute-written
/// particle storage (read) + the compacted `alive_indices` list (read), both
/// visible to the **vertex** stage (the vertex-pull path: each instance pulls
/// `particles[alive_indices[instance_index]]`). Metal — the device the render
/// test runs on — supports reading storage buffers in the vertex stage, so no
/// compute-scatter fallback is needed.
fn gpu_billboard_storage_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let storage = |binding: u32| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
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
fn gpu_billboard_view_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("acacia.particles.gpu.billboard_view_bgl"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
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
    pub pipeline: wgpu::RenderPipeline,
    /// `@group(0)` view-uniform layout (matches the CPU billboard's so the
    /// shared [`VfxViewBuffer`] bind group binds here).
    pub view_layout: wgpu::BindGroupLayout,
    /// `@group(1)` storage layout (particles + alive_indices, both read in the
    /// vertex stage). Used to build each emitter's bind group at draw time.
    pub storage_layout: wgpu::BindGroupLayout,
    /// Unit quad vertex buffer (slot 0): the same corner+uv mesh the CPU
    /// billboard uses; only the instance data moved to a storage pull.
    pub quad_vertex_buffer: wgpu::Buffer,
    /// Unit quad index buffer (6 × u16).
    pub quad_index_buffer: wgpu::Buffer,
    /// Color format the pipeline was built against.
    color_format: wgpu::TextureFormat,
    /// Depth format the pipeline was built against.
    depth_format: wgpu::TextureFormat,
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
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> Self {
        let device = gpu.device();
        let shader = compile_billboard_gpu_shader(device);
        let view_layout = gpu_billboard_view_layout(device);
        let storage_layout = gpu_billboard_storage_layout(device);
        let pipeline = create_gpu_billboard_pipeline(
            device,
            &shader,
            &view_layout,
            &storage_layout,
            color_format,
            depth_format,
            sample_count,
        );

        let quad_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("acacia.particles.gpu.unit_quad_vb"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let quad_index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("acacia.particles.gpu.unit_quad_ib"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_INDICES),
            usage: wgpu::BufferUsages::INDEX,
        });

        Self {
            pipeline,
            view_layout,
            storage_layout,
            quad_vertex_buffer,
            quad_index_buffer,
            color_format,
            depth_format,
            sample_count,
        }
    }

    /// True if the cached pipeline still matches the requested formats / sample
    /// count. The lazy-init system rebuilds when this is false.
    pub fn matches(
        &self,
        color_format: wgpu::TextureFormat,
        depth_format: wgpu::TextureFormat,
        sample_count: u32,
    ) -> bool {
        self.color_format == color_format
            && self.depth_format == depth_format
            && self.sample_count == sample_count
    }
}

/// Preprocess + compile the GPU billboard shader module. Resolves its
/// `#import "particle_common.wgsl"` (for the packed `Particle` struct) through
/// the shared in-memory provider, exactly like [`compile_kernel`]; falls back to
/// raw source on a preprocess error so the device surfaces a precise diagnostic.
fn compile_billboard_gpu_shader(device: &wgpu::Device) -> wgpu::ShaderModule {
    compile_kernel(device, BILLBOARD_GPU_PATH, BILLBOARD_GPU_SHADER_SRC, &[])
}

/// Straight (non-premultiplied) alpha blend, identical to the CPU
/// `render::particle_blend_state`, so GPU billboards composite the same way.
fn gpu_billboard_blend_state() -> wgpu::BlendState {
    wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::SrcAlpha,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
    }
}

/// Create the GPU billboard render pipeline. The vertex stage binds the unit
/// quad at slot 0 (no slot-1 instance buffer — instance data is pulled from the
/// `@group(1)` storage buffers); depth is tested but not written (transparent
/// pass), matching the CPU billboard exactly.
fn create_gpu_billboard_pipeline(
    device: &wgpu::Device,
    shader: &wgpu::ShaderModule,
    view_layout: &wgpu::BindGroupLayout,
    storage_layout: &wgpu::BindGroupLayout,
    color_format: wgpu::TextureFormat,
    depth_format: wgpu::TextureFormat,
    sample_count: u32,
) -> wgpu::RenderPipeline {
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("acacia.particles.gpu.billboard.pipeline_layout"),
        bind_group_layouts: &[Some(view_layout), Some(storage_layout)],
        immediate_size: 0,
    });

    // Only slot 0 (the unit quad). The instance data is pulled from storage via
    // `@builtin(instance_index)`, so there is no slot-1 vertex buffer.
    let vertex_layouts = [quad_vertex_buffer_layout()];

    let color_target = wgpu::ColorTargetState {
        format: color_format,
        blend: Some(gpu_billboard_blend_state()),
        write_mask: wgpu::ColorWrites::ALL,
    };

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("acacia.particles.gpu.billboard.pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            buffers: &vertex_layouts,
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            targets: &[Some(color_target)],
            compilation_options: wgpu::PipelineCompilationOptions::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            ..wgpu::PrimitiveState::default()
        },
        // Depth-test against the scene depth but do NOT write depth: transparent
        // particles must not occlude later transparent draws. Mirrors the CPU
        // billboard pass verbatim.
        depth_stencil: Some(wgpu::DepthStencilState {
            format: depth_format,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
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
    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }
    let pipeline = {
        let gpu = world.get_resource::<GpuDevice>().unwrap();
        VfxGpuBillboardPipeline::new(gpu, color_format, depth_format, sample_count)
    };
    world.insert_resource(pipeline);
}

/// Color/depth/sample formats for the GPU billboard pipeline, selected exactly
/// like the CPU billboard's `render::target_formats`: the color format follows
/// the configured [`VfxBillboardTarget`] (default: the swapchain graph output)
/// via [`billboard_color_format`] so the cached pipeline matches the pass
/// attachment; depth + sample count come from [`RenderTargetSettings`].
fn billboard_target_formats(world: &World) -> (wgpu::TextureFormat, wgpu::TextureFormat, u32) {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .copied()
        .unwrap_or_default();
    let target = world
        .get_resource::<VfxBillboardTarget>()
        .map(|t| t.target.clone())
        .unwrap_or_else(|| VFX_COLOR_TARGET.into());
    (
        billboard_color_format(world, &target),
        settings.depth_format,
        settings.valid_sample_count(),
    )
}

// ---------------------------------------------------------------------------
// GPU indirect render feature
// ---------------------------------------------------------------------------

/// Selected color/depth formats for the GPU particle pass (matches the CPU
/// billboard targets so the two backends composite into the same HDR chain).
fn target_formats(world: &World) -> (wgpu::TextureFormat, wgpu::TextureFormat) {
    let settings = world
        .get_resource::<RenderTargetSettings>()
        .copied()
        .unwrap_or_default();
    (settings.hdr_format, settings.depth_format)
}
