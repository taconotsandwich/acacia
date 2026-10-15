// ---------------------------------------------------------------------------
// The per-frame executor: collecting emitters and preparing their slots
// ---------------------------------------------------------------------------

/// One GPU emitter as this frame runs it.
struct EmitterFrame {
    entity: Entity,
    plan: GpuFramePlan,
    effect: Arc<CompiledEffect>,
    /// Each authored sub-emitter's compiled child (`None` while it loads).
    children: Vec<Option<Arc<CompiledEffect>>>,
    /// The particle cap the emitter asks for.
    requested: u32,
    clear_generation: u32,
    /// The parameters the emitter's values read this frame.
    parameters: Vec<glam::Vec4>,
    /// The transform the emitter's last step ran with.
    position: Vec3,
    rotation: Quat,
    /// Whether the emitter shows this frame (active, enabled, on a layer the
    /// particle camera renders).
    drawn: bool,
    sorting_order: i32,
}

/// The camera the frame sorts and collides against.
#[derive(Clone, Copy)]
struct FrameCamera {
    position: Vec3,
    view_projection: Mat4,
}

fn frame_camera(world: &World) -> Option<FrameCamera> {
    let (_, camera, transform) = acacia_render3d::main_camera3d(world)?;
    Some(FrameCamera {
        position: transform.position,
        view_projection: camera.projection_matrix() * camera.view_matrix(&transform),
    })
}

/// The texture-sheet grid of an effect's first texture-sheet op.
fn compiled_sheet_grid(effect: &CompiledEffect) -> Option<(u32, u32)> {
    effect.ops.ops.iter().find_map(|op| match &op.op {
        crate::compiled::Op::TextureSheet { grid, .. } => Some((grid.x.max(1), grid.y.max(1))),
        _ => None,
    })
}

/// `PreRender`: run every GPU emitter's frame plan on the device and publish
/// the frame's GPU draws. See the [module docs](self).
pub(crate) fn prepare_gpu_particles_system(world: &mut World) {
    let mut draws = world.remove_resource::<GpuDrawList>().unwrap_or_default();
    draws.items.clear();
    if let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) {
        let mut frames = collect_frames(world);
        if let Some(mut state) = take_gpu_state(world, &gpu, !frames.is_empty()) {
            for (entity, sample) in state.readback.drain() {
                if let Some(emitter) = world.get_component_mut::<ParticleSystem3D>(entity) {
                    emitter.record_gpu_sample(sample);
                }
            }
            run_frames(world, &gpu, &mut state, &frames, &mut draws);
            world.insert_resource(state);
        }
        for frame in frames.drain(..) {
            if let Some(emitter) = world.get_component_mut::<ParticleSystem3D>(frame.entity) {
                emitter.return_gpu_plan(frame.plan);
            }
        }
    }
    world.insert_resource(draws);
}

/// The executor's state, built the first frame a GPU emitter needs it.
fn take_gpu_state(world: &mut World, gpu: &GpuDevice, needed: bool) -> Option<GpuParticleState> {
    if let Some(state) = world.remove_resource::<GpuParticleState>() {
        return Some(state);
    }
    if !needed || world.get_resource::<GpuParticlesUnavailable>().is_some() {
        return None;
    }
    let shaders = world
        .get_resource::<ShaderVariantCache>()
        .map(|cache| Arc::clone(cache.library()))?;
    match GpuParticleState::new(gpu, &shaders) {
        Ok(state) => Some(state),
        Err(error) => {
            tracing::warn!(
                %error,
                "the GPU particle kernels are unavailable on this device; GPU particle emitters will not run"
            );
            world.insert_resource(GpuParticlesUnavailable);
            None
        }
    }
}

/// Every 3D emitter running on the GPU backend this frame, in entity order,
/// with the plans the simulate system recorded.
fn collect_frames(world: &mut World) -> Vec<EmitterFrame> {
    let emitter_tid = ComponentTypeId::of::<ParticleSystem3D>();
    let mut entities = Vec::new();
    for table in world.archetypes().tables(IncludeInactive) {
        if table.has_component(emitter_tid) {
            entities.extend(table.rows(IncludeInactive).map(|(_, entity)| entity));
        }
    }
    entities.sort();
    let mut cache = world
        .remove_resource::<CompiledEffectCache>()
        .unwrap_or_default();
    let mask = vfx_camera_mask_3d(world);
    let mut frames: Vec<EmitterFrame> = entities
        .into_iter()
        .filter_map(|entity| emitter_frame(world, &mut cache, entity, mask))
        .collect();
    world.insert_resource(cache);
    for frame in &mut frames {
        if let Some(emitter) = world.get_component_mut::<ParticleSystem3D>(frame.entity) {
            frame.plan = emitter.take_gpu_plan();
        }
    }
    frames
}

fn emitter_frame(
    world: &World,
    cache: &mut CompiledEffectCache,
    entity: Entity,
    mask: u32,
) -> Option<EmitterFrame> {
    let emitter = world.get_component::<ParticleSystem3D>(entity)?;
    if emitter.effective_backend() != ParticleBackend::Gpu
        || emitter.state() == EmitterState::Stopped
    {
        return None;
    }
    let source = try_resolve_effect_ref(world, emitter.effect)?;
    let effect = cache.get(emitter.effect.id(), &source);
    let children = effect
        .sub_emitters
        .iter()
        .map(|desc| {
            try_resolve_effect_ref(world, desc.effect)
                .map(|child| cache.get(desc.effect.id(), &child))
        })
        .collect();
    let core = emitter.core();
    let (position, rotation) = match core.transform {
        Some(transform) => (transform.position, transform.rotation),
        None => world
            .get_component::<GlobalTransform3D>(entity)
            .map_or((Vec3::ZERO, Quat::IDENTITY), |transform| {
                (transform.position, transform.rotation)
            }),
    };
    let parameters = if core.parameters.is_empty() {
        effect.default_parameters.clone()
    } else {
        core.parameters.clone()
    };
    let drawn = world.is_active_in_hierarchy(entity)
        && world.is_component_enabled::<ParticleSystem3D>(entity)
        && emitter_on_camera_layers(world, entity, mask);
    Some(EmitterFrame {
        entity,
        plan: GpuFramePlan::default(),
        requested: emitter
            .capacity_for(effect.lifecycle.max_particles)
            .clamp(1, MAX_PARTICLE_CAPACITY),
        clear_generation: emitter.clear_generation(),
        parameters,
        position,
        rotation,
        drawn,
        sorting_order: emitter.sorting_order,
        effect,
        children,
    })
}

/// Admit a new emitter under the memory budget: reclaim the warm pool and
/// reduce the capacity when needed, or leave it inactive (warning once).
fn admit(
    gpu: &GpuDevice,
    state: &mut GpuParticleState,
    frame: &EmitterFrame,
    budget_bytes: u64,
) -> Result<Option<GpuEmitterSlot>, GpuError> {
    let cost = storage_cost(&frame.effect, &frame.children);
    let granted = match decide_admission(state.budget_state(budget_bytes), frame.requested, cost) {
        AdmissionDecision::Admit { max_particles } => max_particles,
        AdmissionDecision::ReclaimThenAdmit { max_particles }
        | AdmissionDecision::ReclaimAndReduce { max_particles } => {
            state.pool.drain_warm();
            max_particles
        }
        AdmissionDecision::Reject => {
            if state.rejected.insert(frame.entity) {
                tracing::warn!(
                    entity = ?frame.entity,
                    budget_bytes,
                    "GPU particle emitter does not fit the GPU memory budget; it stays inactive until memory frees up"
                );
            }
            return Ok(None);
        }
    };
    if granted < frame.requested && !state.rejected.contains(&frame.entity) {
        tracing::warn!(
            entity = ?frame.entity,
            requested = frame.requested,
            granted,
            "GPU particle emitter runs with fewer particles to fit the GPU memory budget"
        );
    }
    state.rejected.remove(&frame.entity);
    let mut slot = GpuEmitterSlot::new(
        gpu,
        &mut state.pool,
        &frame.effect,
        frame.requested,
        granted,
        cost.bytes(granted),
    )?;
    slot.clear_generation = frame.clear_generation;
    Ok(Some(slot))
}

/// Match a slot's sub-emitter pools to the effect's resolved children:
/// keep the pools whose shape still fits, (re)create the others, release
/// the ones whose child went away. A child whose program does not fit the
/// kernels gets no pool.
fn sync_children(
    gpu: &GpuDevice,
    pool: &mut BufferPool,
    slot: &mut GpuEmitterSlot,
    children: &[Option<Arc<CompiledEffect>>],
) -> Result<(), GpuError> {
    let wanted = if slot.events_capacity == 0 {
        0
    } else {
        children.len()
    };
    while slot.children.len() > wanted {
        if let Some(Some(child)) = slot.children.pop() {
            child.slot.pool.release(pool);
        }
    }
    slot.children.resize_with(wanted, || None);
    for (entry, child) in slot.children.iter_mut().zip(children) {
        let keep = match (entry.as_ref(), child) {
            (Some(existing), Some(child)) => existing.slot.layout() == child_layout(child),
            _ => false,
        };
        if keep {
            continue;
        }
        if let Some(old) = entry.take() {
            old.slot.pool.release(pool);
        }
        let Some(child) = child else {
            continue;
        };
        let Ok(program) = GpuProgram::encode(
            child,
            &child.default_parameters,
            0,
            ProgramRole { child: true },
        ) else {
            continue;
        };
        let mut slot = PoolSlot::new(gpu, pool, child_layout(child), Arc::clone(child))?;
        slot.program.update(gpu, &program, child)?;
        *entry = Some(ChildSlot { slot });
    }
    slot.bytes = slot.main.layout().bytes()
        + events_bytes(slot.events_capacity)
        + slot
            .children
            .iter()
            .flatten()
            .map(|child| child.slot.layout().bytes())
            .sum::<u64>();
    Ok(())
}

/// Bring a sub-emitter pool's program up to date with its child effect
/// (a reloaded effect of the same shape keeps its pool).
fn refresh_child(
    gpu: &GpuDevice,
    child: &mut ChildSlot,
    effect: &Arc<CompiledEffect>,
) -> Result<bool, GpuError> {
    if Arc::ptr_eq(&child.slot.effect, effect) {
        return Ok(true);
    }
    let Ok(program) = GpuProgram::encode(
        effect,
        &effect.default_parameters,
        0,
        ProgramRole { child: true },
    ) else {
        return Ok(false);
    };
    child.slot.program.update(gpu, &program, effect)?;
    child.slot.effect = Arc::clone(effect);
    Ok(true)
}

/// The step uniform that empties a pool (`cs_clear`).
fn clear_step(capacity: u32, index_count: u32) -> GpuStep {
    let mut step = GpuStep {
        spawn: [capacity, 0, 0, 0],
        misc: [0, 0, 0, index_count],
        ..GpuStep::default()
    };
    step_frame(&mut step, Vec3::ZERO, Quat::IDENTITY, Vec3::ZERO);
    step
}
