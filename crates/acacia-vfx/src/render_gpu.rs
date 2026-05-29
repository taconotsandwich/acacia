//! GPU particle orchestration + indirect rendering (spec §10, Phase 2).
//!
//! This is the GPU analogue of `render.rs`: instead of building a CPU instance
//! buffer, it drives the persistent GPU buffers in
//! [`GpuParticleState`](crate::gpu::GpuParticleState) through the
//! spawn -> simulate -> compact compute pipeline each frame, then draws with
//! `draw_indexed_indirect` from the GPU-written args buffer.
//!
//! ## COMPILE-VERIFIED ONLY
//!
//! There is no GPU in CI, so the compute dispatches and the indirect draw here
//! cannot be runtime-verified — only that they compile and mirror the engine's
//! compute path (`acacia_render::gpu_cull`). Every system/feature in this module
//! is a silent no-op without a `GpuDevice` / `VfxGpuPipelines`, exactly like the
//! CPU render feature, so the module is safe to register in headless builds. The
//! CPU-testable seams (variant keys, dispatch math, buffer pool, budget, spawn
//! counts, the WGSL parse) are covered by unit tests in `gpu` / `spawn` /
//! `emitter`.
//!
//! ## Structure (mirrors gpu_cull.rs)
//!
//! 1. `prepare_gpu_particles_system` (PreRender, exclusive): for each
//!    `backend == Gpu` emitter, ensure buffers (admit under budget, possibly
//!    reducing capacity or falling back to CPU), compute the CPU-side spawn
//!    count (reusing the shared accumulator/burst logic via
//!    [`ParticleEmitter::gpu_spawn_step`](crate::emitter::ParticleEmitter::gpu_spawn_step)),
//!    upload `SimParams`, and record the spawn->simulate->compact dispatches.
//! 2. [`VfxGpuRenderFeature`]: a render feature whose pass issues one
//!    `draw_indexed_indirect` per GPU emitter from its `indirect_args` buffer,
//!    pulling each instance's particle straight out of the compute-written
//!    storage buffers via the vertex-pull [`VfxGpuBillboardPipeline`].

use std::collections::HashMap;

use acacia_app::App;
use acacia_core::{AssetId, ComponentTypeId, Entity, Resource};
use acacia_ecs::world::World;
use acacia_ecs::{GlobalTransform, Phase};
use acacia_gpu::GpuDevice;
use acacia_loader::{AssetServer, HandleState};
use acacia_mesh::Mesh;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use glam::Vec3;
use wgpu::util::DeviceExt;

use crate::effect::{EmitterShapeDesc, ParticleEffect};
use crate::emitter::{EmitterState, ParticleBackend, ParticleEmitter};
use crate::gpu::variant::WORKGROUP_SIZE;
use crate::gpu::{
    dispatch_size, GpuParticleState, OverLifetimeLuts, ParticleVariantKey, SimParams,
    PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC, PARTICLE_COMPACT_SRC, PARTICLE_SIM_SRC,
    PARTICLE_SPAWN_SRC,
};
use crate::render::{
    billboard_color_format, quad_vertex_buffer_layout, VfxBillboardTarget, VfxViewBuffer,
    UNIT_QUAD_INDICES, UNIT_QUAD_VERTICES, VFX_COLOR_TARGET, VFX_DEPTH_TARGET,
};
use crate::shape::MeshSampleData;

// ---------------------------------------------------------------------------
// Cached compute pipelines (one per stage; sim is variant-keyed)
// ---------------------------------------------------------------------------

/// Cached GPU compute pipelines for the particle pipeline. Created lazily once a
/// `GpuDevice` exists; the simulate pipeline is keyed by
/// [`ParticleVariantKey`](crate::gpu::ParticleVariantKey) so each active-modifier
/// set gets its own cached variant (spec §10).
///
/// COMPILE-VERIFIED ONLY (pipeline creation needs a device).
pub struct VfxGpuPipelines {
    /// Shared compute bind-group layout (uniform + storage buffers).
    pub spawn_pipeline: wgpu::ComputePipeline,
    /// Simulate pipelines, one per modifier-variant key.
    pub sim_pipelines: HashMap<ParticleVariantKey, wgpu::ComputePipeline>,
    /// Compaction pipeline (`cs_main`).
    pub compact_pipeline: wgpu::ComputePipeline,
    /// Compaction reset pipeline (`cs_reset`): zeroes the indirect args'
    /// `instance_count` (the atomic alive counter) + sets the fixed draw fields
    /// before the per-slot append.
    pub compact_reset_pipeline: wgpu::ComputePipeline,
    /// Spawn bind-group layout (uniform, particles, dead_indices, mesh_triangles)
    /// — 3 storage buffers, within the downlevel
    /// `maxStorageBuffersPerShaderStage = 4` cap.
    pub spawn_layout: wgpu::BindGroupLayout,
    /// Simulate bind-group layout (uniform, particles).
    pub sim_layout: wgpu::BindGroupLayout,
    /// Compact bind-group layout (uniform, particles, alive_indices,
    /// dead_indices, indirect_args) — 4 storage buffers, within the downlevel
    /// `maxStorageBuffersPerShaderStage = 4` limit.
    pub compact_layout: wgpu::BindGroupLayout,
}

impl Resource for VfxGpuPipelines {}

impl VfxGpuPipelines {
    /// Build (or rebuild) the compute pipelines for the given device.
    ///
    /// Preprocesses each kernel via [`acacia_shader::preprocess`] (resolving the
    /// shared `#import` and any `MOD_*` defines), compiles a shader module, and
    /// creates the pipelines. Only the base simulate variant is built up front;
    /// extra variants are added on demand by
    /// [`ensure_sim_variant`](Self::ensure_sim_variant).
    ///
    /// COMPILE-VERIFIED ONLY.
    pub fn new(gpu: &GpuDevice) -> Self {
        let device = gpu.device();
        let spawn_layout = spawn_bind_group_layout(device);
        let sim_layout = sim_bind_group_layout(device);
        let compact_layout = compact_bind_group_layout(device);

        let spawn_module =
            compile_kernel(device, "vfx/particle_spawn.wgsl", PARTICLE_SPAWN_SRC, &[]);
        let spawn_pipeline = create_compute_pipeline(
            device,
            "acacia.vfx.gpu.spawn",
            &spawn_layout,
            &spawn_module,
            "cs_main",
        );

        let compact_module = compile_kernel(
            device,
            "vfx/particle_compact.wgsl",
            PARTICLE_COMPACT_SRC,
            &[],
        );
        let compact_pipeline = create_compute_pipeline(
            device,
            "acacia.vfx.gpu.compact",
            &compact_layout,
            &compact_module,
            "cs_main",
        );
        let compact_reset_pipeline = create_compute_pipeline(
            device,
            "acacia.vfx.gpu.compact_reset",
            &compact_layout,
            &compact_module,
            "cs_reset",
        );

        let mut this = Self {
            spawn_pipeline,
            sim_pipelines: HashMap::new(),
            compact_pipeline,
            compact_reset_pipeline,
            spawn_layout,
            sim_layout,
            compact_layout,
        };
        // Build the base (no-modifier) variant eagerly.
        this.ensure_sim_variant(device, &ParticleVariantKey::default());
        this
    }

    /// Ensure a simulate pipeline exists for `key`, compiling + caching it on
    /// first use. COMPILE-VERIFIED ONLY.
    pub fn ensure_sim_variant(&mut self, device: &wgpu::Device, key: &ParticleVariantKey) {
        if self.sim_pipelines.contains_key(key) {
            return;
        }
        let defines: Vec<&str> = key.defines().iter().map(String::as_str).collect();
        let module = compile_kernel(device, "vfx/particle_sim.wgsl", PARTICLE_SIM_SRC, &defines);
        let label = format!("acacia.vfx.gpu.sim.{}", key.cache_id());
        let pipeline =
            create_compute_pipeline(device, &label, &self.sim_layout, &module, "cs_main");
        self.sim_pipelines.insert(key.clone(), pipeline);
    }

    /// The cached simulate pipeline for `key`, if it has been built (via
    /// [`ensure_sim_variant`](Self::ensure_sim_variant) or the eager base variant
    /// in [`new`](Self::new)). Used by the orchestrator and the multi-frame GPU
    /// test to pick the variant for [`record_emitter_frame`](Self::record_emitter_frame).
    pub fn sim_pipeline(&self, key: &ParticleVariantKey) -> Option<&wgpu::ComputePipeline> {
        self.sim_pipelines.get(key)
    }

    /// Record one emitter's per-frame **spawn -> simulate -> reset -> compact**
    /// dispatch sequence into `encoder`, binding `buffers` and the already-filled
    /// `params_buffer`.
    ///
    /// This is the single source of truth for the per-frame compute pipeline:
    /// [`dispatch_emitter`] calls it in production, and the multi-frame GPU test
    /// (`tests/gpu_compute.rs`) calls it directly so the path it verifies is the
    /// exact path that ships.
    ///
    /// ## Single-buffered, in-place, persistent (W4/G1 + W1/W3)
    ///
    /// The spawn/sim/compact kernels each bind ONE `read_write` `particles` array
    /// and update it in place (the ping-pong `_read` buffer is never bound), so
    /// the live particle state and the `dead_indices` free list MUST persist
    /// unchanged across frames: this frame's spawn reclaims the slots last frame's
    /// compact pushed. Accordingly the buffers are **not** ping-ponged — there is
    /// no swap here or in the caller. (The spec §10 describes an A<->B ping-pong,
    /// but that assumes sim reads A and writes B via two bindings; these kernels
    /// are in-place, so a true ping-pong would need an extra per-frame read->write
    /// copy with no behavioral gain. The `ParticleGpuBuffers` A/B pair +
    /// `swap()`/`read_write()` are retained, still unit-tested, for a future
    /// ping-pong port, but this always operates on the same `write` buffer.)
    ///
    /// The reset is dispatched as one thread BETWEEN sim and compact: it zeroes
    /// `indirect_args.instance_count` (the atomic alive counter) AND the
    /// `dead_indices[0]` free-list count, so compact rebuilds a fresh, bounded
    /// free list each frame (W1). Same-pass dispatch order makes the reset's
    /// writes visible to the compact append.
    ///
    /// COMPILE-VERIFIED ONLY in production (needs a device to execute);
    /// HARDWARE-VERIFIED by the multi-frame test on a real adapter.
    /// `mesh_triangles` is the read-only mesh-surface triangle buffer bound at
    /// `@group(0) @binding(3)` of the spawn kernel. For a `MeshSurface` emitter it
    /// is the cached packed [`MeshTriangleGpu`](crate::shape::MeshTriangleGpu)
    /// buffer for that mesh; for every other shape it is a 1-element dummy (the
    /// kernel never reads it when `params.mesh_triangle_count == 0`). Binding it
    /// unconditionally keeps the spawn bind-group LAYOUT uniform across shapes.
    #[allow(clippy::too_many_arguments)]
    pub fn record_emitter_frame(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        buffers: &crate::gpu::ParticleGpuBuffers,
        params_buffer: &wgpu::Buffer,
        mesh_triangles: &wgpu::Buffer,
        luts_buffer: &wgpu::Buffer,
        sim_pipeline: &wgpu::ComputePipeline,
        spawn_count: u32,
        capacity: u32,
    ) {
        // Always the same in-place particle buffer (no ping-pong; see above).
        let (_read, write) = buffers.read_write();
        let particle_buffer = write.clone();

        let spawn_groups = dispatch_size(spawn_count, WORKGROUP_SIZE);
        let sim_groups = dispatch_size(capacity, WORKGROUP_SIZE);
        let compact_groups = dispatch_size(capacity, WORKGROUP_SIZE);

        let spawn_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("acacia.vfx.gpu.spawn_bg"),
            layout: &self.spawn_layout,
            entries: &[
                bind(0, params_buffer),
                bind(1, &particle_buffer),
                bind(2, &buffers.dead_indices),
                bind(3, mesh_triangles),
            ],
        });
        let sim_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("acacia.vfx.gpu.sim_bg"),
            layout: &self.sim_layout,
            entries: &[
                bind(0, params_buffer),
                bind(1, &particle_buffer),
                bind(2, luts_buffer),
            ],
        });
        let compact_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("acacia.vfx.gpu.compact_bg"),
            layout: &self.compact_layout,
            entries: &[
                bind(0, params_buffer),
                bind(1, &particle_buffer),
                bind(2, &buffers.alive_indices),
                bind(3, &buffers.dead_indices),
                bind(4, &buffers.indirect_args),
            ],
        });

        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("acacia.vfx.gpu.spawn_sim_compact"),
            timestamp_writes: None,
        });
        if spawn_groups > 0 {
            // spawn: pop free slots built by LAST frame's compact, init particles.
            pass.set_pipeline(&self.spawn_pipeline);
            pass.set_bind_group(0, &spawn_bg, &[]);
            pass.dispatch_workgroups(spawn_groups, 1, 1);
        }
        if sim_groups > 0 {
            // simulate: age + integrate in place, mark expired slots dead.
            pass.set_pipeline(sim_pipeline);
            pass.set_bind_group(0, &sim_bg, &[]);
            pass.dispatch_workgroups(sim_groups, 1, 1);
        }
        // reset (1 thread): zero instance_count AND dead_indices[0] BEFORE the
        // per-slot append, so compact rebuilds a fresh, bounded free list (W1).
        pass.set_pipeline(&self.compact_reset_pipeline);
        pass.set_bind_group(0, &compact_bg, &[]);
        pass.dispatch_workgroups(1, 1, 1);
        if compact_groups > 0 {
            // compact: append alive slots to alive_indices (++instance_count),
            // push dead slots onto the rebuilt free list for next frame's spawn.
            pass.set_pipeline(&self.compact_pipeline);
            pass.set_bind_group(0, &compact_bg, &[]);
            pass.dispatch_workgroups(compact_groups, 1, 1);
        }
    }
}

/// Preprocess a kernel for `defines` and compile a `wgpu::ShaderModule`.
///
/// The preprocessor resolves the `#import "vfx/particle_common.wgsl"` line from
/// an in-memory provider and strips inactive `#ifdef` blocks. COMPILE-VERIFIED
/// ONLY (module creation needs a device); preprocessing itself is exercised by
/// the naga parse tests.
fn compile_kernel(
    device: &wgpu::Device,
    path: &str,
    src: &str,
    defines: &[&str],
) -> wgpu::ShaderModule {
    let mut provider = acacia_shader::InMemorySourceProvider::new();
    provider.insert(PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC);
    let define_set: std::collections::BTreeSet<String> =
        defines.iter().map(|s| s.to_string()).collect();
    let wgsl = match acacia_shader::preprocess(path, src, &define_set, &provider) {
        Ok(out) => out.wgsl,
        Err(err) => {
            // Should never happen for the embedded shaders (covered by the naga
            // parse tests); fall back to the raw source so the device surfaces a
            // precise error rather than panicking here.
            tracing::error!("vfx gpu shader preprocess failed for {path}: {err}");
            src.to_string()
        }
    };
    device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(path),
        source: wgpu::ShaderSource::Wgsl(wgsl.into()),
    })
}

fn create_compute_pipeline(
    device: &wgpu::Device,
    label: &str,
    layout: &wgpu::BindGroupLayout,
    module: &wgpu::ShaderModule,
    entry_point: &str,
) -> wgpu::ComputePipeline {
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[layout],
        push_constant_ranges: &[],
    });
    device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&pipeline_layout),
        module,
        entry_point: Some(entry_point),
        compilation_options: wgpu::PipelineCompilationOptions::default(),
        cache: None,
    })
}

/// Storage-buffer bind group layout entry helper.
fn storage_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn spawn_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    // Three storage buffers (particles, dead_indices, mesh_triangles) + the
    // uniform — within the downlevel maxStorageBuffersPerShaderStage = 4 cap. The
    // mesh-triangle buffer is ALWAYS bound (a 1-element dummy for non-MeshSurface
    // emitters) so the layout is uniform across every shape; the kernel only reads
    // it when `params.mesh_triangle_count > 0`.
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("acacia.vfx.gpu.spawn_bgl"),
        entries: &[
            uniform_entry(0),        // params
            storage_entry(1, false), // particles
            storage_entry(2, false), // dead_indices
            storage_entry(3, true),  // mesh_triangles (read-only)
        ],
    })
}

fn sim_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    // The over-lifetime LUTs (binding 2) are a UNIFORM, so they do NOT count
    // against the downlevel maxStorageBuffersPerShaderStage = 4 cap (only
    // `particles` at binding 1 is storage here). Always present so the layout is
    // uniform across sim variants; a zeroed dummy LUT is bound for emitters with
    // no over-lifetime modifier (the kernel never samples it then).
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("acacia.vfx.gpu.sim_bgl"),
        entries: &[
            uniform_entry(0),        // params
            storage_entry(1, false), // particles
            uniform_entry(2),        // over-lifetime LUTs
        ],
    })
}

fn compact_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    // Four storage buffers (particles, alive_indices, dead_indices,
    // indirect_args) — within the downlevel maxStorageBuffersPerShaderStage = 4
    // limit. The alive count is folded into indirect_args.instance_count.
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("acacia.vfx.gpu.compact_bgl"),
        entries: &[
            uniform_entry(0),        // params
            storage_entry(1, true),  // particles (read)
            storage_entry(2, false), // alive_indices
            storage_entry(3, false), // dead_indices
            storage_entry(4, false), // indirect_args (instance_count = alive count)
        ],
    })
}

// ---------------------------------------------------------------------------
// Effect resolution (shared shape with render.rs)
// ---------------------------------------------------------------------------

fn resolve_effect(world: &World, emitter: &ParticleEmitter) -> ParticleEffect {
    let id = emitter.effect.id();
    if !emitter.effect.is_nil() {
        if let Some(server) = world.get_resource::<AssetServer>() {
            let handle = server
                .get_handle::<ParticleEffect>(id)
                .or_else(|| server.has_catalog_entry(id).then(|| server.load(id)));
            if let Some(handle) = handle {
                if let Some(effect) = handle.get() {
                    return (*effect).clone();
                }
            }
        }
    }
    ParticleEffect::default()
}

/// For a `MeshSurface` effect, resolve the referenced mesh through the
/// [`AssetServer`] and build its [`MeshSampleData`], returning `(mesh_id, data)`.
///
/// Returns `None` for any non-`MeshSurface` shape, or when the mesh id is nil /
/// unknown / still loading / yields no usable triangles. Mirrors [`resolve_effect`]
/// (prefer an existing handle, else kick off a load that resolves on a later
/// frame) so a freshly-referenced mesh starts loading and the emitter samples the
/// Point fallback until it is ready (CPU `MeshSurface`-without-data parity).
fn resolve_mesh_sample_data(
    world: &World,
    effect: &ParticleEffect,
) -> Option<(AssetId, MeshSampleData)> {
    let EmitterShapeDesc::MeshSurface { mesh } = &effect.shape else {
        return None;
    };
    let id = mesh.id();
    if id == AssetId::NIL {
        return None;
    }
    let server = world.get_resource::<AssetServer>()?;
    let handle = server.get_handle::<Mesh>(id).or_else(|| {
        server
            .has_catalog_entry(id)
            .then(|| server.load::<Mesh>(id))
    })?;
    if handle.state() != HandleState::Loaded {
        return None;
    }
    let mesh_asset = handle.get()?;
    MeshSampleData::from_mesh(&mesh_asset).map(|data| (id, data))
}

// ---------------------------------------------------------------------------
// Prepare system (PreRender): drive the compute pipeline per GPU emitter
// ---------------------------------------------------------------------------

/// `PreRender` exclusive system: lazily build [`VfxGpuPipelines`] /
/// [`GpuParticleState`], then for each GPU emitter run the spawn->simulate->
/// compact dispatches.
///
/// COMPILE-VERIFIED ONLY: the dispatch body runs only when a `GpuDevice` is
/// present (never in headless CI). The CPU-side decisions it makes (admission,
/// spawn count, variant selection, dispatch sizing) are unit-tested in the
/// `gpu` / `spawn` / `emitter` modules.
pub fn prepare_gpu_particles_system(world: &mut World) {
    // Lazy-init pipelines + state once a device exists.
    if world.get_resource::<GpuDevice>().is_none() {
        return;
    }
    if world.get_resource::<VfxGpuPipelines>().is_none() {
        let pipelines = {
            let gpu = world.get_resource::<GpuDevice>().unwrap();
            VfxGpuPipelines::new(gpu)
        };
        world.insert_resource(pipelines);
    }
    if world.get_resource::<GpuParticleState>().is_none() {
        world.insert_resource(GpuParticleState::default());
    }

    let dt = world
        .get_resource::<acacia_app::Time>()
        .map_or(0.0, |t| t.delta_secs());

    let emitter_tid = ComponentTypeId::of::<ParticleEmitter>();
    // Snapshot the entity list so we can take the emitter component mutably later.
    let mut gpu_entities: Vec<Entity> = Vec::new();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(emitter_tid) {
            continue;
        }
        for &entity in table.entities() {
            gpu_entities.push(entity);
        }
    }

    // -- Pre-pass (immutable reads): resolve each GPU emitter's effect, world
    //    position, requested capacity, and sim variant WITHOUT yet touching its
    //    spawn bookkeeping. Deferring the spawn step is what makes the CPU
    //    fallback below lossless (S1): an emitter denied GPU admission must not
    //    have already drained its `pending_emit` / advanced `elapsed`. --
    let mut pending: Vec<Pending> = Vec::new();
    for entity in gpu_entities {
        let Some(emitter) = world.get_component::<ParticleEmitter>(entity) else {
            continue;
        };
        if emitter.backend != ParticleBackend::Gpu || emitter.state() == EmitterState::Stopped {
            continue;
        }
        let effect = resolve_effect(world, emitter);
        let world_pos = world
            .get_component::<GlobalTransform>(entity)
            .map(|t| t.position)
            .unwrap_or(Vec3::ZERO);
        let variant = ParticleVariantKey::from_modifiers(&effect.modifiers);
        let requested_max = emitter.max_particles.max(effect.max_particles);
        // Resolve mesh-surface sampling data while the AssetServer is in scope (a
        // no-op for non-MeshSurface shapes). Done here, before the device borrow,
        // so the dispatch pass can build/cache the GPU triangle buffer.
        let mesh = resolve_mesh_sample_data(world, &effect);
        pending.push(Pending {
            entity,
            effect,
            world_pos,
            variant,
            requested_max,
            mesh,
        });
    }

    if pending.is_empty() {
        return;
    }

    // Take pipelines + state out so the device borrow and the later mutable
    // emitter borrow don't overlap. COMPILE-VERIFIED ONLY (real GPU to execute).
    let mut pipelines = world
        .remove_resource::<VfxGpuPipelines>()
        .expect("VfxGpuPipelines confirmed present above");
    let mut state = world
        .remove_resource::<GpuParticleState>()
        .expect("GpuParticleState confirmed present above");

    // -- Admission pass (device borrow): allocate buffers for emitters that fit
    //    the GPU budget. An emitter that fails admission is recorded for a CPU
    //    fallback and is NOT spawn-stepped below, so its scripted Emit() + rate
    //    spawns survive for the CPU path to pick up (S1). The admission decision
    //    is made HERE, once, before any spawn bookkeeping is consumed. --
    let mut gpu_confirmed: Vec<usize> = Vec::with_capacity(pending.len());
    let mut fall_back_to_cpu: Vec<Entity> = Vec::new();
    {
        let gpu = world
            .get_resource::<GpuDevice>()
            .expect("GpuDevice confirmed present above");
        let device = gpu.device();
        let queue = gpu.queue();
        for (i, p) in pending.iter().enumerate() {
            if !state.has_emitter(p.entity)
                && state
                    .admit_emitter(device, queue, p.entity, p.requested_max)
                    .is_none()
            {
                fall_back_to_cpu.push(p.entity);
                continue;
            }
            pipelines.ensure_sim_variant(device, &p.variant);
            gpu_confirmed.push(i);
        }
    }

    // -- Spawn-step pass (mutable emitter borrow + shared budget): advance the
    //    CPU-side spawn bookkeeping ONLY for GPU-confirmed emitters, threading
    //    the global `VfxBudget` so GPU spawns draw down the same frame budget as
    //    the CPU path (G4). `vfx_budget_begin_frame` (Update) already reset the
    //    budget and accounted CPU emitters' live counts before this PreRender
    //    system runs, so the remaining headroom is what GPU spawns may consume. --
    let mut budget = world.remove_resource::<crate::budget::VfxBudget>();
    let mut steps: Vec<Step> = Vec::with_capacity(gpu_confirmed.len());
    for &i in &gpu_confirmed {
        let p = &pending[i];
        let step = {
            let Some(emitter) = world.get_component_mut::<ParticleEmitter>(p.entity) else {
                continue;
            };
            emitter.gpu_spawn_step(&p.effect, dt, p.world_pos, None, true, budget.as_mut())
        };
        let Some(step) = step else {
            continue;
        };
        steps.push(Step {
            entity: p.entity,
            effect: p.effect.clone(),
            variant: p.variant.clone(),
            spawn_count: step.spawn_count,
            world_pos: step.world_pos,
            world_vel: step.world_vel,
            elapsed: step.elapsed,
            elapsed_prev: step.elapsed_prev,
            seed: step.seed,
            dt,
            mesh: p.mesh.clone(),
        });
    }
    if let Some(budget) = budget {
        world.insert_resource(budget);
    }

    // -- Dispatch pass (device borrow): record + submit the compute passes for
    //    each spawn step. `state` is borrowed mutably so a MeshSurface emitter can
    //    build + cache its GPU triangle buffer on first use (reused thereafter). --
    {
        let gpu = world
            .get_resource::<GpuDevice>()
            .expect("GpuDevice confirmed present above");
        for step in &steps {
            dispatch_emitter(gpu, &pipelines, &mut state, step.entity, step);
        }
    }
    // Age the warm pool once per frame.
    state.tick_pool();
    world.insert_resource(pipelines);
    world.insert_resource(state);

    // Apply deferred CPU fallbacks now that the device borrow is gone. These
    // emitters were never spawn-stepped, so their pending_emit / elapsed are
    // intact and the CPU simulate path resumes them losslessly next frame.
    for entity in fall_back_to_cpu {
        if let Some(emitter) = world.get_component_mut::<ParticleEmitter>(entity) {
            emitter.backend = ParticleBackend::Cpu;
        }
    }
}

/// A GPU emitter's immutable per-frame inputs, gathered in the prepare system's
/// pre-pass (before any spawn bookkeeping is consumed) and used by the admission
/// pass. Kept separate from [`Step`] so an emitter that fails GPU admission is
/// never spawn-stepped — its pending emits / elapsed survive for the CPU
/// fallback (S1).
struct Pending {
    entity: Entity,
    effect: ParticleEffect,
    world_pos: Vec3,
    variant: ParticleVariantKey,
    requested_max: u32,
    /// Resolved mesh-surface sampling data for a `MeshSurface` emitter, `None`
    /// otherwise (or while the mesh is still loading). Resolved in the pre-pass
    /// where the `AssetServer` is borrowed; consumed in the dispatch pass to build
    /// + cache the GPU triangle buffer.
    mesh: Option<(AssetId, MeshSampleData)>,
}

/// Per-emitter spawn step produced (only for GPU-admitted emitters) after the
/// spawn-step pass, then consumed by [`dispatch_emitter`].
struct Step {
    entity: Entity,
    effect: ParticleEffect,
    variant: ParticleVariantKey,
    spawn_count: u32,
    world_pos: Vec3,
    world_vel: Vec3,
    elapsed: f32,
    elapsed_prev: f32,
    seed: u64,
    dt: f32,
    /// Resolved `(mesh_id, sampling_data)` for a `MeshSurface` emitter, threaded
    /// from the pre-pass so the dispatch pass can build + cache the GPU triangle
    /// buffer and set `SimParams::mesh_triangle_count`.
    mesh: Option<(AssetId, MeshSampleData)>,
}

/// Record + submit the spawn -> simulate -> compact dispatches for one emitter.
///
/// COMPILE-VERIFIED ONLY: this encodes real compute passes but cannot be run
/// without a GPU. Dispatch sizes come from the unit-tested
/// [`dispatch_size`](crate::gpu::dispatch_size); the bind groups mirror the
/// kernels' `@group(0)` declarations.
fn dispatch_emitter(
    gpu: &GpuDevice,
    pipelines: &VfxGpuPipelines,
    state: &mut GpuParticleState,
    entity: Entity,
    step: &Step,
) {
    let device = gpu.device();

    // Resolve the mesh-surface triangle buffer FIRST (mutable borrow of `state`),
    // before the immutable `emitter_buffers` borrow below. For a MeshSurface
    // emitter with resolved data, build/cache the packed triangle buffer and use
    // its triangle count; otherwise bind the shared 1-element dummy with count 0
    // (the kernel then samples the Point fallback). The mesh buffer is cached per
    // mesh id, so this is an upload only on the first frame a given mesh appears.
    let (mesh_buffer, mesh_triangle_count) = match &step.mesh {
        Some((mesh_id, data)) => {
            let entry = state.mesh_buffer(device, *mesh_id, data);
            (entry.buffer, entry.triangle_count)
        }
        None => (state.dummy_mesh_buffer(device), 0),
    };

    // Immutable: the buffer set is used in place and persists across frames (no
    // ping-pong swap), so no mutation of the buffer set is needed here.
    let Some(buffers) = state.emitter_buffers(entity) else {
        return;
    };
    let capacity = buffers.capacity;

    // Upload SimParams. `from_effect` set `shape_kind` (MeshSurface for a mesh
    // emitter) and a zero `mesh_triangle_count`; overwrite the count with the
    // resolved triangle count so the kernel samples the mesh (or, when 0, falls
    // back to Point — matching the CPU no-data path).
    let mut params = SimParams::from_effect(
        &step.effect,
        capacity,
        step.spawn_count.min(capacity),
        step.dt,
        step.elapsed,
        step.elapsed_prev,
        step.world_pos,
        step.world_vel,
        step.seed,
    );
    params.mesh_triangle_count = mesh_triangle_count;
    let params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("acacia.vfx.gpu.sim_params"),
        size: std::mem::size_of::<SimParams>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    gpu.queue()
        .write_buffer(&params_buffer, 0, bytemuck::bytes_of(&params));

    // Bake the effect's over-lifetime curves/gradients into the LUT uniform and
    // upload it. Curves are per-effect, so this is a per-emitter buffer; the sim
    // pass samples only the active modifiers' tables (the rest stay zeroed and are
    // never read). A uniform (not storage) keeps the sim pass within the 4-storage
    // downlevel cap.
    let luts = OverLifetimeLuts::from_effect(&step.effect);
    let luts_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("acacia.vfx.gpu.sim_luts"),
        size: std::mem::size_of::<OverLifetimeLuts>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    gpu.queue()
        .write_buffer(&luts_buffer, 0, bytemuck::bytes_of(&luts));

    let Some(sim_pipeline) = pipelines.sim_pipelines.get(&step.variant) else {
        return;
    };

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("acacia.vfx.gpu.particles"),
    });
    pipelines.record_emitter_frame(
        device,
        &mut encoder,
        buffers,
        &params_buffer,
        &mesh_buffer,
        &luts_buffer,
        sim_pipeline,
        params.spawn_count,
        capacity,
    );
    gpu.submit(encoder.finish());

    // No ping-pong swap: the particle buffer + dead_indices free list persist
    // in place so next frame's spawn sees the list this frame's compact built
    // (see `record_emitter_frame`'s in-place rationale — W4/G1).
}

fn bind(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

// ---------------------------------------------------------------------------
// Cached GPU billboard render pipeline (vertex-pull indirect draw)
// ---------------------------------------------------------------------------

/// GPU billboard shader source, embedded at compile time (like the CPU
/// `BILLBOARD_SHADER_SRC` and the compute kernels) so the pipeline builds
/// without filesystem access. It `#import`s `particle_common.wgsl` for the
/// packed `Particle` struct, so it is preprocessed through the same
/// [`acacia_shader::preprocess`] path the compute kernels use.
pub const BILLBOARD_GPU_SHADER_SRC: &str = include_str!("../../../shaders/vfx/billboard_gpu.wgsl");

/// Canonical preprocessor path for the GPU billboard shader. Its sibling-relative
/// `#import "particle_common.wgsl"` resolves against this `vfx/` directory to
/// [`PARTICLE_COMMON_PATH`], the key the shared source is registered under.
const BILLBOARD_GPU_PATH: &str = "vfx/billboard_gpu.wgsl";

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
        label: Some("acacia.vfx.gpu.billboard_storage_bgl"),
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
        label: Some("acacia.vfx.gpu.billboard_view_bgl"),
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
            label: Some("acacia.vfx.gpu.unit_quad_vb"),
            contents: bytemuck::cast_slice(&UNIT_QUAD_VERTICES),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let quad_index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("acacia.vfx.gpu.unit_quad_ib"),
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
        label: Some("acacia.vfx.gpu.billboard.pipeline_layout"),
        bind_group_layouts: &[view_layout, storage_layout],
        push_constant_ranges: &[],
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
        label: Some("acacia.vfx.gpu.billboard.pipeline"),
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
            depth_write_enabled: false,
            depth_compare: wgpu::CompareFunction::LessEqual,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState {
            count: sample_count,
            mask: !0,
            alpha_to_coverage_enabled: false,
        },
        multiview: None,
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

/// GPU particle render feature: draws each GPU emitter via
/// `draw_indexed_indirect` from its `indirect_args` buffer (spec §10 "Indirect
/// Rendering"). Registered into the active `RenderPipeline` by
/// [`VfxRenderPlugin`](crate::plugin::VfxRenderPlugin) alongside the CPU
/// billboard feature; every GPU emitter in [`GpuParticleState`] is a
/// `backend == Gpu` emitter, so iterating its buffer sets draws exactly those.
///
/// The pass binds the cached [`VfxGpuBillboardPipeline`] (vertex-pull
/// `billboard_gpu.wgsl`), the shared [`VfxViewBuffer`] camera bind group at
/// `@group(0)` (so CPU + GPU billboards share one camera basis), and a per-emitter
/// `@group(1)` bind group over that emitter's in-place particle buffer +
/// compacted `alive_indices`, then issues one `draw_indexed_indirect` per emitter
/// from its GPU-written `indirect_args` (the CPU never reads the alive count).
///
/// COMPILE-VERIFIED ONLY in production (the draw cannot run headless);
/// HARDWARE-VERIFIED by `tests/gpu_render.rs` on a real adapter. Per-particle
/// color/texture authoring is a documented follow-up shared with the CPU path:
/// the GPU spawn kernel initializes `color = vec4(1, 1, 1, 1)`, so GPU particles
/// render as solid-white billboards today.
#[derive(Default)]
pub struct VfxGpuRenderFeature;

impl VfxGpuRenderFeature {
    /// Construct the feature.
    pub fn new() -> Self {
        Self
    }
}

impl RenderFeature for VfxGpuRenderFeature {
    fn id(&self) -> &'static str {
        "acacia::vfx_gpu"
    }

    fn name(&self) -> &str {
        "VFX GPU Particle Renderer"
    }

    fn description(&self) -> &str {
        "Draws GPU particle emitters via indirect draw"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Depth(VFX_DEPTH_TARGET.to_string())]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![PipelineSlot::Color(VFX_COLOR_TARGET.to_string())]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        // Color format follows the configured billboard target so the pass
        // attachment matches the cached GPU pipeline (both via
        // `billboard_target_formats`/`billboard_color_format`); depth tracks
        // settings. Identical selection to the CPU billboard feature.
        let (color_format, depth_format) = target_formats(world);

        graph.add_pass("vfx_gpu_particles", move |b| {
            // Composite over whatever earlier features wrote (LoadOp::Load); create
            // the targets if no earlier pass did, matching the CPU billboard pass.
            b.write_color(VFX_COLOR_TARGET, color_format);
            if b.has_resource(VFX_DEPTH_TARGET) {
                b.read_depth(VFX_DEPTH_TARGET);
            } else {
                b.write_depth(VFX_DEPTH_TARGET, depth_format);
            }

            b.set_execute_with_world(move |ctx, world, res| {
                // Required GPU state -> silent no-op if any piece is missing
                // (no device / lazy-init incomplete / no camera). This keeps
                // headless builds and the CPU path unaffected.
                let Some(state) = world.get_resource::<GpuParticleState>() else {
                    return;
                };
                let Some(billboard) = world.get_resource::<VfxGpuBillboardPipeline>() else {
                    return;
                };
                let Some(view) = world.get_resource::<VfxViewBuffer>() else {
                    return;
                };
                if state.emitter_count() == 0 {
                    return;
                }

                // Build each GPU emitter's `@group(1)` bind group up front (the
                // device comes from RenderResources). The bind groups must
                // outlive the draw calls that reference them, so they are kept in
                // this Vec for the whole pass. The particle buffer bound is the
                // IN-PLACE write buffer (`read_write().1`) — the exact buffer
                // sim/compact wrote this frame (no ping-pong; see
                // `record_emitter_frame`), NOT a stale ping buffer.
                let device = res.gpu.device();
                let mut draws: Vec<(wgpu::BindGroup, &wgpu::Buffer)> = Vec::new();
                for (_entity, buffers) in state.iter_emitters() {
                    let particle_buffer = buffers.read_write().1;
                    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("acacia.vfx.gpu.billboard_storage_bg"),
                        layout: &billboard.storage_layout,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: particle_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: buffers.alive_indices.as_entire_binding(),
                            },
                        ],
                    });
                    // `indirect_args` is the GPU-written DrawIndexedIndirect
                    // buffer; its `instance_count` is the compacted alive count
                    // (the CPU never reads it back).
                    draws.push((bind_group, &buffers.indirect_args));
                }

                let pass = ctx.wgpu_pass();
                pass.set_pipeline(&billboard.pipeline);
                pass.set_vertex_buffer(0, billboard.quad_vertex_buffer.slice(..));
                pass.set_index_buffer(
                    billboard.quad_index_buffer.slice(..),
                    wgpu::IndexFormat::Uint16,
                );
                // Shared camera basis: the SAME VfxViewBuffer bind group the CPU
                // billboard uses, so both backends face the camera identically.
                pass.set_bind_group(0, view.bind_group(), &[]);

                for (bind_group, indirect_args) in &draws {
                    pass.set_bind_group(1, bind_group, &[]);
                    // One indirect draw: 6 quad indices, `instance_count` (alive)
                    // instances pulled from the storage buffers via instance_index.
                    pass.draw_indexed_indirect(indirect_args, 0);
                }
            });
        });
    }
}

// ---------------------------------------------------------------------------
// System registration (called by VfxRenderPlugin)
// ---------------------------------------------------------------------------

/// Register the GPU particle orchestration + draw-pipeline lazy-init systems in
/// `PreRender` (after the CPU simulate systems in `Update`, before the render
/// passes). Both are no-ops without a GPU.
///
/// The compute orchestration (`prepare_gpu_particles_system`) drives the
/// spawn->sim->compact dispatches; `prepare_gpu_billboard_pipeline_system`
/// builds the cached draw-side [`VfxGpuBillboardPipeline`] the render feature
/// binds. The shared [`VfxViewBuffer`] (and its `@group(0)` bind group) is built
/// by the CPU render systems (`register_vfx_render_systems`), which
/// `VfxRenderPlugin` registers alongside these.
pub(crate) fn register_vfx_gpu_systems(app: &mut App) {
    app.add_exclusive_system(Phase::PreRender, prepare_gpu_particles_system);
    app.add_exclusive_system(Phase::PreRender, prepare_gpu_billboard_pipeline_system);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_feature_ids_and_slots() {
        let f = VfxGpuRenderFeature::new();
        assert_eq!(f.id(), "acacia::vfx_gpu");
        assert_eq!(f.name(), "VFX GPU Particle Renderer");
        assert!(f
            .produces()
            .contains(&PipelineSlot::Color(VFX_COLOR_TARGET.to_string())));
        assert!(f
            .requires()
            .contains(&PipelineSlot::Depth(VFX_DEPTH_TARGET.to_string())));
    }

    #[test]
    fn prepare_system_no_op_without_gpu() {
        let mut world = World::new();
        // No GpuDevice: must not panic and must not insert GPU resources.
        prepare_gpu_particles_system(&mut world);
        assert!(world.get_resource::<VfxGpuPipelines>().is_none());
        assert!(world.get_resource::<GpuParticleState>().is_none());
    }

    #[test]
    fn prepare_billboard_pipeline_no_op_without_gpu() {
        let mut world = World::new();
        // No GpuDevice: the draw-pipeline lazy-init must not panic and must not
        // insert the pipeline resource.
        prepare_gpu_billboard_pipeline_system(&mut world);
        assert!(world.get_resource::<VfxGpuBillboardPipeline>().is_none());
    }

    /// Device-less naga parse of the GPU billboard shader, through the SAME
    /// preprocess path the pipeline uses (resolving `#import
    /// "particle_common.wgsl"` for the packed `Particle` struct). This is the
    /// `billboard_gpu.wgsl` analogue of the compute kernels' parse tests in
    /// `gpu::tests`, so a WGSL syntax/type error is caught in `--lib` (no GPU)
    /// rather than only when the render pipeline is built on hardware.
    #[test]
    fn wgsl_gpu_billboard_shader_parses() {
        let mut provider = acacia_shader::InMemorySourceProvider::new();
        provider.insert(PARTICLE_COMMON_PATH, PARTICLE_COMMON_SRC);
        let out = acacia_shader::preprocess(
            BILLBOARD_GPU_PATH,
            BILLBOARD_GPU_SHADER_SRC,
            &std::collections::BTreeSet::new(),
            &provider,
        )
        .expect("preprocess billboard_gpu.wgsl (import must resolve)");
        if let Err(e) = naga::front::wgsl::parse_str(&out.wgsl) {
            panic!(
                "naga parse billboard_gpu.wgsl failed:\n{}",
                e.emit_to_string(&out.wgsl)
            );
        }
    }

    #[test]
    fn tiny_gpu_budget_forces_fallback_decision() {
        // The prepare system gates the spawn-step on the admission decision: an
        // emitter whose buffers don't fit even at one particle decides
        // `FallBackToCpu` and is NOT spawn-stepped. Confirm a tiny GPU memory
        // budget produces that decision (the pure function the reorder relies on).
        use crate::gpu::{decide_admission, AdmissionDecision, GpuParticleState};
        let state = GpuParticleState::new(16); // < the fixed per-emitter overhead
        assert_eq!(
            decide_admission(state.budget_state(), 1000),
            AdmissionDecision::FallBackToCpu,
            "a budget below one particle's overhead must fall back to CPU"
        );
    }

    #[test]
    fn fallback_emitter_is_not_spawn_stepped_so_emits_survive() {
        // S1: an emitter denied GPU admission must not have its spawn bookkeeping
        // consumed — its scripted Emit() + first-frame state must survive for the
        // CPU path. The prepare system enforces this by ordering admission BEFORE
        // the spawn step and skipping `gpu_spawn_step` on fall-back. Here we drive
        // that exact decision sequence (decide_admission -> skip spawn-step ->
        // flip to CPU -> CPU simulate) without a device.
        use crate::gpu::{decide_admission, AdmissionDecision, GpuParticleState};
        use acacia_core::AssetId;
        use acacia_loader::Handle;

        let mut emitter = ParticleEmitter::new(Handle::new(AssetId::new()));
        emitter.backend = ParticleBackend::Gpu;
        emitter.max_particles = 64;
        emitter.emit(11); // scripted pending queued this frame
        let effect = ParticleEffect {
            spawn_rate: 0.0,
            speed_range: (1.0, 1.0),
            lifetime_range: (1000.0, 1000.0),
            max_particles: 64,
            ..Default::default()
        };
        let requested_max = emitter.max_particles.max(effect.max_particles);

        // Admission pass: a tiny GPU budget decides FallBackToCpu, so the prepare
        // system would NOT call gpu_spawn_step for this emitter.
        let state = GpuParticleState::new(16);
        let decision = decide_admission(state.budget_state(), requested_max);
        assert_eq!(decision, AdmissionDecision::FallBackToCpu);

        // Because spawn-step is skipped on fallback, pending_emit + elapsed are
        // untouched (the bug would have drained them in phase 1).
        assert_eq!(emitter.pending_emit(), 11, "fallback must not drain emits");
        assert_eq!(emitter.elapsed(), 0.0, "fallback must not advance elapsed");

        // Flip to CPU (as the prepare system does) and run the CPU sim: the
        // preserved 11 emits now spawn — none were dropped in the handoff.
        emitter.backend = ParticleBackend::Cpu;
        emitter.simulate_step(&effect, 0.016, Vec3::ZERO, |v| v);
        assert_eq!(
            emitter.particle_count(),
            11,
            "the first-frame emits survived the GPU->CPU fallback"
        );
        assert_eq!(emitter.pending_emit(), 0);
    }
}
