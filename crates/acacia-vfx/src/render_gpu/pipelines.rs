// ---------------------------------------------------------------------------
// Compute pipelines and bind-group layouts
// ---------------------------------------------------------------------------

/// The bind-group layouts of every GPU particle kernel and of the draws'
/// `@group(3)`. See each kernel's WGSL for the bindings.
pub(crate) struct GpuLayouts {
    pub spawn: acacia_gpu::api::BindGroupLayout,
    pub sim: acacia_gpu::api::BindGroupLayout,
    pub compact: acacia_gpu::api::BindGroupLayout,
    pub release: acacia_gpu::api::BindGroupLayout,
    pub sort: acacia_gpu::api::BindGroupLayout,
    pub collision: acacia_gpu::api::BindGroupLayout,
    /// Built by [`gpu_emitter_bind_group_layout`], the same function the
    /// draw pipelines' layout comes from, so the bind groups built against
    /// it bind to those pipelines.
    pub draw: acacia_gpu::api::BindGroupLayout,
}

fn layout_entry(
    binding: u32,
    visibility: acacia_gpu::api::ShaderStages,
    ty: acacia_gpu::api::BindingType,
) -> acacia_gpu::api::BindGroupLayoutEntry {
    acacia_gpu::api::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    }
}

pub(crate) fn uniform_binding(dynamic: bool, size: Option<u64>) -> acacia_gpu::api::BindingType {
    acacia_gpu::api::BindingType::Buffer {
        ty: acacia_gpu::api::BufferBindingType::Uniform,
        has_dynamic_offset: dynamic,
        min_binding_size: size.and_then(acacia_gpu::api::BufferSize::new),
    }
}

pub(crate) fn storage_binding(read_only: bool) -> acacia_gpu::api::BindingType {
    acacia_gpu::api::BindingType::Buffer {
        ty: acacia_gpu::api::BufferBindingType::Storage { read_only },
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

/// An unfilterable float texture read with `textureLoad` (curve rows, scene
/// depth).
pub(crate) fn texel_binding() -> acacia_gpu::api::BindingType {
    acacia_gpu::api::BindingType::Texture {
        sample_type: acacia_gpu::api::TextureSampleType::Float { filterable: false },
        view_dimension: acacia_gpu::api::TextureViewDimension::D2,
        multisampled: false,
    }
}

impl GpuLayouts {
    fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        use acacia_gpu::api::ShaderStages;
        let compute = ShaderStages::COMPUTE;
        let step = Some(STEP_BINDING_SIZE);
        let program = Some(std::mem::size_of::<GpuProgram>() as u64);
        let make = |label: &str, entries: &[acacia_gpu::api::BindGroupLayoutEntry]| {
            gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        Ok(Self {
            spawn: make(
                "acacia.particles.gpu.spawn_bgl",
                &[
                    layout_entry(0, compute, uniform_binding(false, program)),
                    layout_entry(1, compute, uniform_binding(true, step)),
                    layout_entry(2, compute, texel_binding()),
                    layout_entry(3, compute, storage_binding(false)),
                    layout_entry(4, compute, storage_binding(false)),
                    layout_entry(5, compute, storage_binding(true)),
                    layout_entry(6, compute, storage_binding(true)),
                ],
            )?,
            sim: make(
                "acacia.particles.gpu.sim_bgl",
                &[
                    layout_entry(0, compute, uniform_binding(false, program)),
                    layout_entry(1, compute, uniform_binding(true, step)),
                    layout_entry(2, compute, texel_binding()),
                    layout_entry(3, compute, storage_binding(false)),
                    layout_entry(4, compute, storage_binding(false)),
                    layout_entry(5, compute, storage_binding(false)),
                ],
            )?,
            compact: make(
                "acacia.particles.gpu.compact_bgl",
                &[
                    layout_entry(0, compute, uniform_binding(true, step)),
                    layout_entry(1, compute, storage_binding(false)),
                    layout_entry(2, compute, storage_binding(false)),
                    layout_entry(3, compute, storage_binding(false)),
                    layout_entry(4, compute, storage_binding(false)),
                ],
            )?,
            release: make(
                "acacia.particles.gpu.release_bgl",
                &[
                    layout_entry(0, compute, uniform_binding(false, program)),
                    layout_entry(1, compute, uniform_binding(true, step)),
                    layout_entry(2, compute, texel_binding()),
                    layout_entry(3, compute, storage_binding(false)),
                    layout_entry(4, compute, storage_binding(false)),
                    layout_entry(5, compute, storage_binding(true)),
                    layout_entry(6, compute, storage_binding(true)),
                ],
            )?,
            sort: make(
                "acacia.particles.gpu.sort_bgl",
                &[
                    layout_entry(0, compute, uniform_binding(true, Some(SORT_BINDING_SIZE))),
                    layout_entry(1, compute, storage_binding(true)),
                    layout_entry(2, compute, storage_binding(false)),
                    layout_entry(3, compute, storage_binding(false)),
                    layout_entry(4, compute, storage_binding(true)),
                ],
            )?,
            collision: make(
                "acacia.particles.gpu.collision_bgl",
                &[
                    layout_entry(
                        0,
                        compute,
                        uniform_binding(
                            false,
                            Some(std::mem::size_of::<GpuCollisionStep>() as u64),
                        ),
                    ),
                    layout_entry(1, compute, storage_binding(false)),
                    layout_entry(2, compute, storage_binding(true)),
                    layout_entry(3, compute, storage_binding(true)),
                    layout_entry(4, compute, storage_binding(false)),
                    layout_entry(5, compute, texel_binding()),
                ],
            )?,
            draw: gpu_emitter_bind_group_layout(gpu)?,
        })
    }
}

/// Every GPU particle compute pipeline. Created once a device and the baked
/// shader library exist; none depends on the effect, so one set runs every
/// emitter.
pub(crate) struct VfxGpuPipelines {
    pub layouts: GpuLayouts,
    pub spawn: acacia_gpu::api::ComputePipeline,
    pub spawn_commit: acacia_gpu::api::ComputePipeline,
    pub sim: acacia_gpu::api::ComputePipeline,
    pub compact_reset: acacia_gpu::api::ComputePipeline,
    pub compact: acacia_gpu::api::ComputePipeline,
    pub compact_clear: acacia_gpu::api::ComputePipeline,
    pub release: acacia_gpu::api::ComputePipeline,
    pub release_commit: acacia_gpu::api::ComputePipeline,
    pub sort_keys: acacia_gpu::api::ComputePipeline,
    pub sort_step: acacia_gpu::api::ComputePipeline,
    pub sort_write: acacia_gpu::api::ComputePipeline,
    pub collision: acacia_gpu::api::ComputePipeline,
}

impl Resource for VfxGpuPipelines {}

#[cfg(target_arch = "wasm32")]
unsafe impl Send for VfxGpuPipelines {}
#[cfg(target_arch = "wasm32")]
unsafe impl Sync for VfxGpuPipelines {}

impl VfxGpuPipelines {
    /// Build every pipeline from the baked shader packages.
    pub(crate) fn new(gpu: &GpuDevice, shaders: &ShaderLibrary) -> Result<Self, ShaderError> {
        let layouts = GpuLayouts::new(gpu)?;
        let module = |package: &str, label: &str| compile_kernel(gpu, shaders, package, label);
        let spawn = module("vfx_particle_spawn", "vfx/particle_spawn.wgsl")?;
        let sim = module("vfx_particle_sim", "vfx/particle_sim.wgsl")?;
        let compact = module("vfx_particle_compact", "vfx/particle_compact.wgsl")?;
        let events = module("vfx_particle_events", "vfx/particle_events.wgsl")?;
        let sort = module("vfx_particle_sort", "vfx/particle_sort.wgsl")?;
        let collision = module("vfx_particle_collision", "vfx/particle_collision.wgsl")?;
        let pipeline = |label: &str,
                        layout: &acacia_gpu::api::BindGroupLayout,
                        module: &acacia_gpu::api::ShaderModule,
                        entry: &str| {
            create_compute_pipeline(gpu, label, layout, module, entry)
        };
        Ok(Self {
            spawn: pipeline(
                "acacia.particles.gpu.spawn",
                &layouts.spawn,
                &spawn,
                "cs_main",
            )?,
            spawn_commit: pipeline(
                "acacia.particles.gpu.spawn_commit",
                &layouts.spawn,
                &spawn,
                "cs_commit",
            )?,
            sim: pipeline("acacia.particles.gpu.sim", &layouts.sim, &sim, "cs_main")?,
            compact_reset: pipeline(
                "acacia.particles.gpu.compact_reset",
                &layouts.compact,
                &compact,
                "cs_reset",
            )?,
            compact: pipeline(
                "acacia.particles.gpu.compact",
                &layouts.compact,
                &compact,
                "cs_main",
            )?,
            compact_clear: pipeline(
                "acacia.particles.gpu.compact_clear",
                &layouts.compact,
                &compact,
                "cs_clear",
            )?,
            release: pipeline(
                "acacia.particles.gpu.release",
                &layouts.release,
                &events,
                "cs_release",
            )?,
            release_commit: pipeline(
                "acacia.particles.gpu.release_commit",
                &layouts.release,
                &events,
                "cs_commit",
            )?,
            sort_keys: pipeline(
                "acacia.particles.gpu.sort_keys",
                &layouts.sort,
                &sort,
                "cs_keys",
            )?,
            sort_step: pipeline(
                "acacia.particles.gpu.sort_step",
                &layouts.sort,
                &sort,
                "cs_step",
            )?,
            sort_write: pipeline(
                "acacia.particles.gpu.sort_write",
                &layouts.sort,
                &sort,
                "cs_write",
            )?,
            collision: pipeline(
                "acacia.particles.gpu.collision",
                &layouts.collision,
                &collision,
                "cs_main",
            )?,
            layouts,
        })
    }
}

/// Resolve a baked kernel package and create its backend module.
/// Composition, validation and backend compilation happened at build time.
fn compile_kernel(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    package_name: &str,
    label: &str,
) -> Result<acacia_gpu::api::ShaderModule, ShaderError> {
    let package = shaders
        .package(&VariantKey::new(package_name, BTreeSet::new()))?
        .clone();
    Ok(
        gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some(label),
            package: &package,
        })?,
    )
}

fn create_compute_pipeline(
    gpu: &GpuDevice,
    label: &str,
    layout: &acacia_gpu::api::BindGroupLayout,
    module: &acacia_gpu::api::ShaderModule,
    entry_point: &str,
) -> Result<acacia_gpu::api::ComputePipeline, GpuError> {
    let pipeline_layout =
        gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &[Some(layout)],
            immediate_size: 0,
        })?;
    gpu.create_compute_pipeline(&acacia_gpu::api::ComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        module,
        entry_point: Some(entry_point),
        compilation_options: acacia_gpu::api::PipelineCompilationOptions::default(),
        cache: None,
    })
}
