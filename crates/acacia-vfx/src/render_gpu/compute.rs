/// Resolve a baked kernel package for `defines` and create its backend module.
/// Composition, validation, and backend compilation have already happened in
/// the build-time shader AOT step.
fn compile_kernel(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    package_name: &str,
    defines: BTreeSet<String>,
    label: &str,
) -> Result<acacia_gpu::api::ShaderModule, ShaderError> {
    let package = shaders
        .package(&VariantKey::new(package_name, defines))?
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

/// Storage-buffer bind group layout entry helper.
fn storage_entry(binding: u32, read_only: bool) -> acacia_gpu::api::BindGroupLayoutEntry {
    acacia_gpu::api::BindGroupLayoutEntry {
        binding,
        visibility: acacia_gpu::api::ShaderStages::COMPUTE,
        ty: acacia_gpu::api::BindingType::Buffer {
            ty: acacia_gpu::api::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn uniform_entry(binding: u32) -> acacia_gpu::api::BindGroupLayoutEntry {
    acacia_gpu::api::BindGroupLayoutEntry {
        binding,
        visibility: acacia_gpu::api::ShaderStages::COMPUTE,
        ty: acacia_gpu::api::BindingType::Buffer {
            ty: acacia_gpu::api::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn spawn_bind_group_layout(gpu: &GpuDevice) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    // Three storage buffers (particles, dead_indices, mesh_triangles) + the
    // uniform — within the downlevel maxStorageBuffersPerShaderStage = 4 cap. The
    // mesh-triangle buffer is ALWAYS bound (a 1-element dummy for non-MeshSurface
    // emitters) so the layout is uniform across every shape; the kernel only reads
    // it when `params.mesh_triangle_count > 0`.
    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("acacia.particles.gpu.spawn_bgl"),
        entries: &[
            uniform_entry(0),        // params
            storage_entry(1, false), // particles
            storage_entry(2, false), // dead_indices
            storage_entry(3, true),  // mesh_triangles (read-only)
        ],
    })
}

fn sim_bind_group_layout(gpu: &GpuDevice) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    // The over-lifetime LUTs (binding 2) are a UNIFORM, so they do NOT count
    // against the downlevel maxStorageBuffersPerShaderStage = 4 cap (only
    // `particles` at binding 1 is storage here). Always present so the layout is
    // uniform across sim variants; a zeroed dummy LUT is bound for emitters with
    // no over-lifetime modifier (the kernel never samples it then).
    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("acacia.particles.gpu.sim_bgl"),
        entries: &[
            uniform_entry(0),        // params
            storage_entry(1, false), // particles
            uniform_entry(2),        // over-lifetime LUTs
        ],
    })
}

fn compact_bind_group_layout(
    gpu: &GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, GpuError> {
    // Four storage buffers (particles, alive_indices, dead_indices,
    // indirect_args) — within the downlevel maxStorageBuffersPerShaderStage = 4
    // limit. The alive count is folded into indirect_args.instance_count.
    gpu.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("acacia.particles.gpu.compact_bgl"),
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

fn resolve_effect(world: &World, emitter: &ParticleSystem3D) -> ParticleEffect {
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
/// unknown / still loading / yields no usable triangles. Delegates the actual
/// resolve + build to the shared [`crate::shape::resolve_mesh_sample_data`] so the
/// GPU prepare path and the CPU simulate path resolve the same mesh identically
/// (and take the same Point fallback until it loads — CPU/GPU parity).
fn resolve_mesh_sample_data(
    world: &World,
    effect: &ParticleEffect,
) -> Option<(AssetId, MeshSampleData)> {
    let EmitterShapeDesc::MeshSurface { mesh } = &effect.shape else {
        return None;
    };
    let id = mesh.id();
    let server = world.get_resource::<AssetServer>()?;
    crate::shape::resolve_mesh_sample_data(&server, id).map(|data| (id, data))
}

// ---------------------------------------------------------------------------
// CPU-only admission
// ---------------------------------------------------------------------------

/// Why an authored effect cannot be simulated by the GPU backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CpuOnlyReason {
    /// Releasing a sub-emitter needs the parent particle's position at its
    /// birth/death/collision — CPU-side state the GPU sim only has in device
    /// memory, so honoring it here would mean a per-frame readback.
    SubEmitters,
    /// The GPU draw is a vertex-pull billboard: a ribbon needs each particle's
    /// recent positions and an instanced mesh needs the authored mesh's
    /// geometry, neither of which this path builds.
    RenderMode,
    /// The swept collision query runs against the physics world through a
    /// [`CollisionProvider`](crate::events::CollisionProvider), which the GPU
    /// sim has no way to call from a compute kernel — so neither collision
    /// events nor the contact response would ever fire there.
    Collision,
}

/// Decide whether an effect must be handed to the CPU backend, and why.
///
/// Every reason is a capability the GPU path does not have. Rather than drop
/// the authored behavior on the floor, the caller hands the whole emitter to the
/// CPU backend through the deferred lossless fallback and warns once.
fn cpu_only_reason(effect: &ParticleEffect) -> Option<CpuOnlyReason> {
    if !effect.sub_emitters.is_empty() {
        return Some(CpuOnlyReason::SubEmitters);
    }
    if matches!(effect.render_mode, RenderMode::Trail | RenderMode::Mesh) {
        return Some(CpuOnlyReason::RenderMode);
    }
    if effect.events.collision || effect.collision.response {
        return Some(CpuOnlyReason::Collision);
    }
    None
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
        let gpu = world
            .get_resource::<GpuDevice>()
            .expect("checked above")
            .clone();
        let Some(shaders) = world
            .get_resource::<ShaderVariantCache>()
            .map(|cache| Arc::clone(cache.library()))
        else {
            return;
        };
        match VfxGpuPipelines::new(&gpu, shaders) {
            Ok(pipelines) => world.insert_resource(pipelines),
            Err(error) => {
                tracing::error!(%error, "failed to initialize VFX GPU pipelines");
                return;
            }
        }
    }
    if world.get_resource::<GpuParticleState>().is_none() {
        world.insert_resource(GpuParticleState::default());
    }

    let dt = world
        .get_resource::<acacia_app::Time>()
        .map_or(0.0, |t| t.delta_secs());

    let emitter_tid = ComponentTypeId::of::<ParticleSystem3D>();
    // Snapshot the entity list so we can take the emitter component mutably later.
    let mut gpu_entities: Vec<Entity> = Vec::new();
    for table in world.archetypes().tables(Active) {
        if !table.has_component(emitter_tid) {
            continue;
        }
        for (_, entity) in table.rows(Active) {
            if !world.is_component_enabled::<ParticleSystem3D>(entity) {
                continue;
            }
            gpu_entities.push(entity);
        }
    }

    // -- Pre-pass (immutable reads): resolve each GPU emitter's effect, world
    //    position, requested capacity, and sim variant WITHOUT yet touching its
    //    spawn bookkeeping. Deferring the spawn step is what makes the CPU
    //    fallback below lossless (S1): an emitter denied GPU admission must not
    //    have already drained its `pending_emit` / advanced `elapsed`. --
    let mut pending: Vec<Pending> = Vec::new();
    // Emitters to hand back to the CPU backend at the end of this system, after
    // the device borrow is gone. Filled by the pre-pass (sub-emitters) and the
    // admission pass (no GPU room / no shader variant); in both cases the
    // emitter is never spawn-stepped here, so the handover is lossless.
    let mut fall_back_to_cpu: Vec<Entity> = Vec::new();
    for entity in gpu_entities {
        let Some(emitter) = world.get_component::<ParticleSystem3D>(entity) else {
            continue;
        };
        if emitter.backend != ParticleBackend::Gpu || emitter.state() == EmitterState::Stopped {
            continue;
        }
        let effect = resolve_effect(world, &emitter);
        if let Some(reason) = cpu_only_reason(&effect) {
            match reason {
                CpuOnlyReason::SubEmitters => tracing::warn!(
                    entity = ?entity,
                    sub_emitters = effect.sub_emitters.len(),
                    "particle effect authors sub-emitters, which only the CPU backend releases; simulating this emitter on the CPU"
                ),
                CpuOnlyReason::RenderMode => tracing::warn!(
                    entity = ?entity,
                    render_mode = ?effect.render_mode,
                    "particle effect authors a render mode only the CPU backend draws; simulating this emitter on the CPU"
                ),
                CpuOnlyReason::Collision => tracing::warn!(
                    entity = ?entity,
                    events = effect.events.collision,
                    response = effect.collision.response,
                    "particle effect collides with the world, which only the CPU backend queries; simulating this emitter on the CPU"
                ),
            }
            fall_back_to_cpu.push(entity);
            continue;
        }
        let world_pos = world
            .get_component::<GlobalTransform3D>(entity)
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
        // Still hand over the emitters the pre-pass rejected: an effect that is
        // *only* sub-emitters would otherwise warn every frame and never
        // simulate at all.
        apply_cpu_fallbacks(world, fall_back_to_cpu);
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
    {
        let gpu = world
            .get_resource::<GpuDevice>()
            .expect("GpuDevice confirmed present above")
            .clone();
        for (i, p) in pending.iter().enumerate() {
            if !state.has_emitter(p.entity) {
                match state.admit_emitter(&gpu, p.entity, p.requested_max) {
                    Ok(Some(_)) => {}
                    Ok(None) => {
                        fall_back_to_cpu.push(p.entity);
                        continue;
                    }
                    Err(error) => {
                        tracing::warn!(%error, "failed to allocate GPU particle emitter");
                        fall_back_to_cpu.push(p.entity);
                        continue;
                    }
                }
            }
            if let Err(error) = pipelines.ensure_sim_variant(&gpu, &p.variant) {
                tracing::warn!(%error, "failed to initialize GPU particle shader variant");
                state.release_emitter(p.entity);
                fall_back_to_cpu.push(p.entity);
                continue;
            }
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
            let Some(emitter) = world.get_component_mut::<ParticleSystem3D>(p.entity) else {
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
            if let Err(error) = dispatch_emitter(&gpu, &pipelines, &mut state, step.entity, step) {
                tracing::warn!(%error, entity = ?step.entity, "failed to dispatch GPU particles");
            }
        }
    }
    // Age the warm pool once per frame.
    state.tick_pool();
    world.insert_resource(pipelines);
    world.insert_resource(state);

    apply_cpu_fallbacks(world, fall_back_to_cpu);
}

/// Apply the deferred CPU fallbacks once the device borrow is gone.
///
/// These emitters were never spawn-stepped, so their `pending_emit` / `elapsed`
/// are intact and the CPU simulate path resumes them losslessly next frame.
/// Flipping the backend is also what makes the pre-pass's sub-emitter warning
/// fire once per emitter rather than every frame: a CPU-backed emitter is
/// skipped by this system entirely.
fn apply_cpu_fallbacks(world: &mut World, entities: Vec<Entity>) {
    for entity in entities {
        if let Some(emitter) = world.get_component_mut::<ParticleSystem3D>(entity) {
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
) -> Result<(), GpuError> {
    // Resolve the mesh-surface triangle buffer FIRST (mutable borrow of `state`),
    // before the immutable `emitter_buffers` borrow below. For a MeshSurface
    // emitter with resolved data, build/cache the packed triangle buffer and use
    // its triangle count; otherwise bind the shared 1-element dummy with count 0
    // (the kernel then samples the Point fallback). The mesh buffer is cached per
    // mesh id, so this is an upload only on the first frame a given mesh appears.
    let (mesh_buffer, mesh_triangle_count) = match &step.mesh {
        Some((mesh_id, data)) => {
            let entry = state.mesh_buffer(gpu, *mesh_id, data)?;
            (entry.buffer, entry.triangle_count)
        }
        None => (state.dummy_mesh_buffer(gpu)?, 0),
    };

    // Immutable: the buffer set is used in place and persists across frames (no
    // ping-pong swap), so no mutation of the buffer set is needed here.
    let Some(buffers) = state.emitter_buffers(entity) else {
        return Ok(());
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
    let params_buffer = gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
        label: Some("acacia.particles.gpu.sim_params"),
        size: std::mem::size_of::<SimParams>() as u64,
        usage: acacia_gpu::api::BufferUsages::UNIFORM | acacia_gpu::api::BufferUsages::COPY_DST,
    })?;

    // Bake the effect's over-lifetime curves/gradients into the LUT uniform and
    // upload it. Curves are per-effect, so this is a per-emitter buffer; the sim
    // pass samples only the active modifiers' tables (the rest stay zeroed and are
    // never read). A uniform (not storage) keeps the sim pass within the 4-storage
    // downlevel cap.
    let luts = OverLifetimeLuts::from_effect(&step.effect);
    let luts_buffer = gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
        label: Some("acacia.particles.gpu.sim_luts"),
        size: std::mem::size_of::<OverLifetimeLuts>() as u64,
        usage: acacia_gpu::api::BufferUsages::UNIFORM | acacia_gpu::api::BufferUsages::COPY_DST,
    })?;

    let Some(sim_pipeline) = pipelines.sim_pipelines.get(&step.variant) else {
        return Ok(());
    };

    let mut encoder = gpu.create_command_encoder(&acacia_gpu::api::CommandEncoderDescriptor {
        label: Some("acacia.particles.gpu.particles"),
    });
    encoder.write_buffer(&params_buffer, 0, bytemuck::bytes_of(&params));
    encoder.write_buffer(&luts_buffer, 0, bytemuck::bytes_of(&luts));
    pipelines.record_emitter_frame(
        gpu,
        &mut encoder,
        buffers,
        &params_buffer,
        &mesh_buffer,
        &luts_buffer,
        sim_pipeline,
        params.spawn_count,
        capacity,
    )?;
    gpu.submit(encoder.finish())?;

    // No ping-pong swap: the particle buffer + dead_indices free list persist
    // in place so next frame's spawn sees the list this frame's compact built
    // (see `record_emitter_frame`'s in-place rationale — W4/G1).
    Ok(())
}

fn bind(binding: u32, buffer: &acacia_gpu::api::Buffer) -> acacia_gpu::api::BindGroupEntry<'_> {
    acacia_gpu::api::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}
