use std::collections::BTreeSet;

use acacia_core::Resource;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::keyed_sort::KeyedSort;
use acacia_shader::{PipelineBatch, ShaderError, ShaderLibrary, VariantKey};

use crate::gpu::GpuProgram;
use crate::render::gpu_draw::gpu_emitter_bind_group_layout;

use super::collision::GpuCollisionStep;
use super::slot::{SORT_BINDING_SIZE, STEP_BINDING_SIZE};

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
    /// Built by [`gpu_emitter_bind_group_layout`]. The draw pipelines are
    /// built against this very layout, so the bind groups created from it
    /// bind to them.
    pub draw: acacia_gpu::api::BindGroupLayout,
}

fn layout_entry(
    binding: u32,
    visibility: acacia_rhi::ShaderStages,
    ty: acacia_rhi::BindingType,
) -> acacia_rhi::BindGroupLayoutEntry {
    acacia_rhi::BindGroupLayoutEntry {
        binding,
        visibility,
        ty,
        count: None,
    }
}

pub(crate) fn uniform_binding(dynamic: bool, size: Option<u64>) -> acacia_rhi::BindingType {
    acacia_rhi::BindingType::Buffer {
        ty: acacia_rhi::BufferBindingType::Uniform,
        has_dynamic_offset: dynamic,
        min_binding_size: size.filter(|&size| size > 0),
    }
}

pub(crate) fn storage_binding(read_only: bool) -> acacia_rhi::BindingType {
    acacia_rhi::BindingType::Buffer {
        ty: acacia_rhi::BufferBindingType::Storage { read_only },
        has_dynamic_offset: false,
        min_binding_size: None,
    }
}

/// An unfilterable float texture read with `textureLoad` (curve rows, scene
/// depth).
pub(crate) fn texel_binding() -> acacia_rhi::BindingType {
    acacia_rhi::BindingType::Texture {
        sample_type: acacia_rhi::TextureSampleType::Float { filterable: false },
        view_dimension: acacia_rhi::TextureViewDimension::D2,
        multisampled: false,
    }
}

impl GpuLayouts {
    fn new(gpu: &GpuDevice) -> Result<Self, GpuError> {
        use acacia_rhi::ShaderStages;
        let compute = ShaderStages::COMPUTE;
        let step = Some(STEP_BINDING_SIZE);
        let program = Some(std::mem::size_of::<GpuProgram>() as u64);
        let make = |label: &str, entries: &[acacia_rhi::BindGroupLayoutEntry]| {
            let desc = acacia_rhi::BindGroupLayoutDescriptor::new(entries.to_vec()).with_label(label);
            gpu.create_bind_group_layout(&desc)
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
                        uniform_binding(false, Some(std::mem::size_of::<GpuCollisionStep>() as u64)),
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
    /// The shared sort, run between `sort_keys` and `sort_write`.
    pub keyed_sort: KeyedSort,
    pub sort_write: acacia_gpu::api::ComputePipeline,
    pub collision: acacia_gpu::api::ComputePipeline,
}

impl Resource for VfxGpuPipelines {}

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
        let mut batch = PipelineBatch::default();
        let mut take_compute =
            |label: &str,
             layout: &acacia_gpu::api::BindGroupLayout,
             module: &acacia_gpu::api::ShaderModule,
             entry: &str| { batch.take(create_compute_pipeline(gpu, label, layout, module, entry)) };
        let spawn_p = take_compute("acacia.particles.gpu.spawn", &layouts.spawn, &spawn, "cs_main");
        let spawn_commit = take_compute("acacia.particles.gpu.spawn_commit", &layouts.spawn, &spawn, "cs_commit");
        let sim_p = take_compute("acacia.particles.gpu.sim", &layouts.sim, &sim, "cs_main");
        let compact_reset = take_compute(
            "acacia.particles.gpu.compact_reset",
            &layouts.compact,
            &compact,
            "cs_reset",
        );
        let compact_p = take_compute("acacia.particles.gpu.compact", &layouts.compact, &compact, "cs_main");
        let compact_clear = take_compute(
            "acacia.particles.gpu.compact_clear",
            &layouts.compact,
            &compact,
            "cs_clear",
        );
        let release = take_compute("acacia.particles.gpu.release", &layouts.release, &events, "cs_release");
        let release_commit = take_compute(
            "acacia.particles.gpu.release_commit",
            &layouts.release,
            &events,
            "cs_commit",
        );
        let sort_keys = take_compute("acacia.particles.gpu.sort_keys", &layouts.sort, &sort, "cs_keys");
        let sort_write = take_compute("acacia.particles.gpu.sort_write", &layouts.sort, &sort, "cs_write");
        let collision_p = take_compute(
            "acacia.particles.gpu.collision",
            &layouts.collision,
            &collision,
            "cs_main",
        );
        let keyed_sort = batch.take(KeyedSort::new(gpu, shaders));
        batch.finish()?;
        Ok(Self {
            spawn: spawn_p.expect("completed pipeline batch"),
            spawn_commit: spawn_commit.expect("completed pipeline batch"),
            sim: sim_p.expect("completed pipeline batch"),
            compact_reset: compact_reset.expect("completed pipeline batch"),
            compact: compact_p.expect("completed pipeline batch"),
            compact_clear: compact_clear.expect("completed pipeline batch"),
            release: release.expect("completed pipeline batch"),
            release_commit: release_commit.expect("completed pipeline batch"),
            sort_keys: sort_keys.expect("completed pipeline batch"),
            keyed_sort: keyed_sort.expect("completed pipeline batch"),
            sort_write: sort_write.expect("completed pipeline batch"),
            collision: collision_p.expect("completed pipeline batch"),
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
    Ok(gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
        label: Some(label),
        package: &package,
    })?)
}

fn create_compute_pipeline(
    gpu: &GpuDevice,
    label: &str,
    layout: &acacia_gpu::api::BindGroupLayout,
    module: &acacia_gpu::api::ShaderModule,
    entry_point: &str,
) -> Result<acacia_gpu::api::ComputePipeline, GpuError> {
    let pipeline_layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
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
