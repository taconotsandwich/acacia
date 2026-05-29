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
//!    `draw_indexed_indirect` per GPU emitter from its `indirect_args` buffer.

use std::collections::HashMap;

use acacia_app::App;
use acacia_core::{ComponentTypeId, Entity, Resource};
use acacia_ecs::world::World;
use acacia_ecs::{GlobalTransform, Phase};
use acacia_gpu::GpuDevice;
use acacia_loader::AssetServer;
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use glam::Vec3;

use crate::effect::ParticleEffect;
use crate::emitter::{EmitterState, ParticleBackend, ParticleEmitter};
use crate::gpu::variant::WORKGROUP_SIZE;
use crate::gpu::{
    dispatch_size, GpuParticleState, ParticleVariantKey, SimParams, PARTICLE_COMMON_PATH,
    PARTICLE_COMMON_SRC, PARTICLE_COMPACT_SRC, PARTICLE_SIM_SRC, PARTICLE_SPAWN_SRC,
};
use crate::render::{VFX_COLOR_TARGET, VFX_DEPTH_TARGET};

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
    /// Spawn bind-group layout (uniform, particles, dead_indices).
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
    #[allow(clippy::too_many_arguments)]
    pub fn record_emitter_frame(
        &self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        buffers: &crate::gpu::ParticleGpuBuffers,
        params_buffer: &wgpu::Buffer,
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
            ],
        });
        let sim_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("acacia.vfx.gpu.sim_bg"),
            layout: &self.sim_layout,
            entries: &[bind(0, params_buffer), bind(1, &particle_buffer)],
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
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("acacia.vfx.gpu.spawn_bgl"),
        entries: &[
            uniform_entry(0),        // params
            storage_entry(1, false), // particles
            storage_entry(2, false), // dead_indices
        ],
    })
}

fn sim_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("acacia.vfx.gpu.sim_bgl"),
        entries: &[
            uniform_entry(0),        // params
            storage_entry(1, false), // particles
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

    // Collect the GPU emitters' CPU-side spawn steps first (immutable-ish reads
    // of effect + transform, mutable on the emitter component for its
    // accumulator/elapsed). Two-phase to satisfy the borrow checker, mirroring
    // render.rs's prepare system.
    let mut steps: Vec<Step> = Vec::new();

    let emitter_tid = ComponentTypeId::of::<ParticleEmitter>();
    // Snapshot the entity list so we can take the emitter component mutably.
    let mut gpu_entities: Vec<Entity> = Vec::new();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(emitter_tid) {
            continue;
        }
        for &entity in table.entities() {
            gpu_entities.push(entity);
        }
    }

    for entity in gpu_entities {
        // Read effect + transform with an immutable borrow.
        let (effect, world_pos) = {
            let Some(emitter) = world.get_component::<ParticleEmitter>(entity) else {
                continue;
            };
            if emitter.backend != ParticleBackend::Gpu || emitter.state() == EmitterState::Stopped {
                continue;
            }
            let effect = resolve_effect(world, emitter);
            let pos = world
                .get_component::<GlobalTransform>(entity)
                .map(|t| t.position)
                .unwrap_or(Vec3::ZERO);
            (effect, pos)
        };

        // Advance the emitter's CPU bookkeeping + compute the spawn count via
        // the SHARED accumulator/burst logic (no duplication).
        let step = {
            let Some(emitter) = world.get_component_mut::<ParticleEmitter>(entity) else {
                continue;
            };
            emitter.gpu_spawn_step(&effect, dt, world_pos, None, true, None)
        };
        let Some(step) = step else {
            continue;
        };

        let variant = ParticleVariantKey::from_modifiers(&effect.modifiers);
        let requested_max = {
            let emitter = world.get_component::<ParticleEmitter>(entity).unwrap();
            emitter.max_particles.max(effect.max_particles)
        };

        steps.push(Step {
            entity,
            effect,
            variant,
            requested_max,
            spawn_count: step.spawn_count,
            world_pos: step.world_pos,
            world_vel: step.world_vel,
            elapsed: step.elapsed,
            elapsed_prev: step.elapsed_prev,
            seed: step.seed,
            dt,
        });
    }

    if steps.is_empty() {
        return;
    }

    // Dispatch phase: take pipelines + state out, run the compute passes, put
    // them back. COMPILE-VERIFIED ONLY (requires a real GPU to execute).
    let mut pipelines = world
        .remove_resource::<VfxGpuPipelines>()
        .expect("VfxGpuPipelines confirmed present above");
    let mut state = world
        .remove_resource::<GpuParticleState>()
        .expect("GpuParticleState confirmed present above");
    // Emitters that could not be admitted to the GPU; flipped to CPU after the
    // `GpuDevice` borrow is released (can't take `world` mutably while it is
    // held). Deferred so the immutable device borrow and the mutable emitter
    // borrow don't overlap.
    let mut fall_back_to_cpu: Vec<Entity> = Vec::new();
    {
        let gpu = world
            .get_resource::<GpuDevice>()
            .expect("GpuDevice confirmed present above");
        let device = gpu.device();
        let queue = gpu.queue();
        for step in &steps {
            // Ensure the emitter has GPU buffers (admit under budget, seeding the
            // free list so frame 1 can spawn). A CPU fallback (None) flips the
            // emitter's backend so the CPU path takes over next frame.
            if !state.has_emitter(step.entity)
                && state
                    .admit_emitter(device, queue, step.entity, step.requested_max)
                    .is_none()
            {
                fall_back_to_cpu.push(step.entity);
                continue;
            }
            pipelines.ensure_sim_variant(device, &step.variant);
            dispatch_emitter(gpu, &pipelines, &state, step.entity, step);
        }
    }
    // Age the warm pool once per frame.
    state.tick_pool();
    world.insert_resource(pipelines);
    world.insert_resource(state);

    // Apply deferred CPU fallbacks now that the device borrow is gone.
    for entity in fall_back_to_cpu {
        if let Some(emitter) = world.get_component_mut::<ParticleEmitter>(entity) {
            emitter.backend = ParticleBackend::Cpu;
        }
    }
}

/// Per-emitter work gathered in the prepare system's first phase, then consumed
/// by [`dispatch_emitter`] in the second phase.
struct Step {
    entity: Entity,
    effect: ParticleEffect,
    variant: ParticleVariantKey,
    requested_max: u32,
    spawn_count: u32,
    world_pos: Vec3,
    world_vel: Vec3,
    elapsed: f32,
    elapsed_prev: f32,
    seed: u64,
    dt: f32,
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
    state: &GpuParticleState,
    entity: Entity,
    step: &Step,
) {
    let device = gpu.device();
    // Immutable: the buffer set is used in place and persists across frames (no
    // ping-pong swap), so no mutation of the buffer set is needed here.
    let Some(buffers) = state.emitter_buffers(entity) else {
        return;
    };
    let capacity = buffers.capacity;

    // Upload SimParams.
    let params = SimParams::from_effect(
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
    let params_buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("acacia.vfx.gpu.sim_params"),
        size: std::mem::size_of::<SimParams>() as u64,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    gpu.queue()
        .write_buffer(&params_buffer, 0, bytemuck::bytes_of(&params));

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
// GPU indirect render feature (seam)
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
/// billboard feature; it only draws emitters whose `backend == Gpu`.
///
/// COMPILE-VERIFIED ONLY: the indirect draw cannot run headless. The pass is a
/// documented parallel to the CPU [`VfxBillboardFeature`](crate::render::VfxBillboardFeature);
/// wiring the GPU instance vertex buffer + a GPU-particle vertex layout into the
/// billboard pipeline is a follow-up (see the inline notes in
/// [`build`](RenderFeature::build)).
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
        let (color_format, depth_format) = target_formats(world);

        graph.add_pass("vfx_gpu_particles", move |b| {
            b.write_color(VFX_COLOR_TARGET, color_format);
            if b.has_resource(VFX_DEPTH_TARGET) {
                b.read_depth(VFX_DEPTH_TARGET);
            } else {
                b.write_depth(VFX_DEPTH_TARGET, depth_format);
            }

            b.set_execute_with_world(move |ctx, world, _res| {
                // COMPILE-VERIFIED ONLY. Required GPU state -> no-op if absent.
                let Some(state) = world.get_resource::<GpuParticleState>() else {
                    return;
                };
                if state.emitter_count() == 0 {
                    return;
                }
                let _pass = ctx.wgpu_pass();
                // Per the spec the draw is:
                //
                //     pass.set_pipeline(&gpu_billboard_pipeline);
                //     pass.set_vertex_buffer(0, quad.slice(..));
                //     pass.set_vertex_buffer(1, emitter.alive_particles.slice(..));
                //     pass.set_index_buffer(quad_index.slice(..), Uint16);
                //     pass.draw_indexed_indirect(&emitter.indirect_args, 0);
                //
                // Wiring this needs a GPU-particle vertex layout (the billboard
                // shader currently consumes the CPU `ParticleInstance3D`) and a
                // pipeline that reads the compacted alive list. That is a
                // documented follow-up; the indirect args buffer is already
                // produced by the compact kernel, so this seam only needs the
                // draw-side pipeline. Kept as a no-op here so headless builds and
                // the CPU path are unaffected.
                let _ = state;
            });
        });
    }
}

// ---------------------------------------------------------------------------
// System registration (called by VfxRenderPlugin)
// ---------------------------------------------------------------------------

/// Register the GPU particle orchestration system in `PreRender` (after the CPU
/// simulate systems in `Update`, before the render passes). No-op without a GPU.
pub(crate) fn register_vfx_gpu_systems(app: &mut App) {
    app.add_exclusive_system(Phase::PreRender, prepare_gpu_particles_system);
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
}
