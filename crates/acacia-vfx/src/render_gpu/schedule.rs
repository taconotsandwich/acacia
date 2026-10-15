// ---------------------------------------------------------------------------
// The per-frame executor: what each slot runs
// ---------------------------------------------------------------------------

/// One sub-emitter pool's work this frame.
struct ChildScript {
    index: usize,
    /// Dynamic offset of the pool's clear, when it needs one.
    clear: Option<u32>,
    /// The step's dynamic offset and its release threads.
    step: Option<(u32, u32)>,
}

/// One sorted pool's bitonic passes: the dynamic offsets of the key pass
/// (reused by the write pass), then of every compare-and-swap pass.
struct SortScript {
    /// `None` for the emitter's own pool, `Some(i)` for sub-emitter `i`'s.
    pool: Option<usize>,
    offsets: Vec<u32>,
}

/// What one emitter's slot runs this frame, recorded before the uniform
/// ring is uploaded and encoded after.
struct SlotScript {
    id: GpuEmitterId,
    frame: u64,
    step_deltas: Vec<f32>,
    child_dt: f32,
    /// Dynamic offset of the emitter pool's clear, when it needs one.
    clear: Option<u32>,
    /// Each step's dynamic offset and spawn threads.
    steps: Vec<(u32, u32)>,
    children: Vec<ChildScript>,
    sorts: Vec<SortScript>,
    /// Leading bytes of the events buffer to zero before the frame: the
    /// birth and death counters, plus the collision counter after a clear.
    clear_events: Option<u64>,
    /// The sub-emitters released this frame, consuming the collision events
    /// the previous frame recorded.
    released: bool,
    /// The draws this slot contributes once the frame is submitted.
    draws: Vec<GpuDrawItem>,
    /// The pool the emitter's particles move out of, when it grew this
    /// frame.
    grow: Option<GrowCopy>,
}

/// The step uniform of one planned emitter step, in a pool of `capacity`
/// that spawns up to `limit` live particles.
fn main_step(
    plan: &GpuFramePlan,
    step: &crate::gpu::GpuStepPlan,
    effect: &CompiledEffect,
    (capacity, limit): (u32, u32),
    index_count: u32,
) -> GpuStep {
    let (residual, shift, timed) = step.trail.map_or((0.0, 0, false), |tick| {
        (tick.residual, tick.shift, tick.timed)
    });
    let mut flags = 0;
    if timed {
        flags |= STEP_TRAIL_TIMED;
    }
    if step.capture {
        flags |= STEP_CAPTURE;
    }
    let mut gpu_step = GpuStep {
        time: [step.dt, step.time, residual, effect.trail_interval],
        spawn: [capacity, step.spawn, step.first_record, step.record_count],
        misc: [plan.seed, shift, flags, index_count],
        limits: [limit, 0, 0, 0],
        ..GpuStep::default()
    };
    step_frame(
        &mut gpu_step,
        plan.position,
        plan.rotation,
        step.emitter_velocity,
    );
    gpu_step
}

/// The event kind a sub-emitter releases on (`EVENT_*`).
fn event_kind(event: SubEmitterEventDesc) -> u32 {
    match event {
        SubEmitterEventDesc::Birth => 0,
        SubEmitterEventDesc::Death => 1,
        SubEmitterEventDesc::Collision => 2,
    }
}

/// The step uniform of one sub-emitter's release and step.
fn child_step(step: &crate::gpu::GpuChildStep, capacity: u32, index_count: u32) -> GpuStep {
    let (residual, shift, timed) = step.trail.map_or((0.0, 0, false), |tick| {
        (tick.residual, tick.shift, tick.timed)
    });
    let mut gpu_step = GpuStep {
        time: [step.dt, step.time, residual, step.effect.trail_interval],
        spawn: [capacity, step.count, event_kind(step.event), 0],
        limits: [step.spawn, 0, 0, 0],
        misc: [
            step.seed,
            shift,
            if timed { STEP_TRAIL_TIMED } else { 0 },
            index_count,
        ],
        ..GpuStep::default()
    };
    step_frame(&mut gpu_step, Vec3::ZERO, Quat::IDENTITY, Vec3::ZERO);
    gpu_step
}

/// Push one sorted pool's bitonic passes into the ring.
fn push_sort(
    ring: &mut UniformRing,
    count: u32,
    mode: u32,
    camera: Vec3,
    position: [f32; 4],
    rotation: Quat,
) -> Vec<u32> {
    let base = GpuSortStep {
        pass_info: [0, 0, count, mode],
        camera: camera.extend(0.0).to_array(),
        emitter_position: position,
        emitter_rotation: rotation.to_array(),
    };
    let mut offsets = vec![ring.push(&base)];
    let mut k = 2;
    while k <= count {
        let mut j = k / 2;
        while j > 0 {
            offsets.push(ring.push(&GpuSortStep {
                pass_info: [j, k, count, mode],
                ..base
            }));
            j /= 2;
        }
        k *= 2;
    }
    offsets
}

/// Everything a slot's preparation reads besides the slot.
struct SlotInputs<'a> {
    world: &'a World,
    budget_bytes: u64,
    cameras: FrameCameras,
}

/// The `MeshSurface` triangles `frame`'s spawn kernel samples, uploaded on
/// first use: the mesh and its triangle count. A 2D emitter samples none
/// (its shapes are the planar ones).
#[cfg(feature = "particles3d")]
fn spawn_mesh_of(
    gpu: &GpuDevice,
    state: &mut GpuParticleState,
    mesh_cache: &mut MeshSampleDataCache,
    world: &World,
    frame: &EmitterFrame,
) -> Option<(AssetId, u32)> {
    if frame.planar() {
        return None;
    }
    let mesh = frame.effect.shape.mesh?;
    let server = world.get_resource::<AssetServer>()?;
    let samples = mesh_cache.get_or_build(&server, mesh)?;
    state
        .spawn_mesh(gpu, mesh, samples)
        .map(|uploaded| (mesh, uploaded.triangles))
}

#[cfg(not(feature = "particles3d"))]
fn spawn_mesh_of(
    _gpu: &GpuDevice,
    _state: &mut GpuParticleState,
    _mesh_cache: &mut MeshSampleDataCache,
    _world: &World,
    _frame: &EmitterFrame,
) -> Option<(AssetId, u32)> {
    None
}

/// Get `frame`'s slot ready for this frame (admitted, its sub-emitter pools
/// matched, its programs, records and draw states uploaded) and record what
/// it runs. `None` when the emitter does not run on the device this frame.
fn prepare_slot(
    gpu: &GpuDevice,
    state: &mut GpuParticleState,
    mesh_cache: &mut MeshSampleDataCache,
    frame: &EmitterFrame,
    inputs: &SlotInputs<'_>,
) -> Result<Option<SlotScript>, GpuError> {
    let id = frame.id;
    let effect = &frame.effect;
    let planar = frame.planar();
    let spawn_mesh = spawn_mesh_of(gpu, state, mesh_cache, inputs.world, frame);
    let triangles = spawn_mesh.map_or(0, |(_, triangles)| triangles);
    let role = ProgramRole {
        child: false,
        planar,
    };
    let Ok(program) = GpuProgram::encode(effect, &frame.parameters, triangles, role) else {
        // The capability report named the limit it exceeds.
        state.release(id);
        return Ok(None);
    };
    let index_count = state.index_count(gpu, inputs.world, effect);
    let child_index_counts: Vec<u32> = frame
        .children
        .iter()
        .map(|child| {
            child
                .as_ref()
                .map_or(0, |child| state.index_count(gpu, inputs.world, child))
        })
        .collect();
    let fit = state.slots.get(&id).map(|slot| {
        let cleared = slot.clear_generation != frame.clear_generation;
        slot.shape().fit(effect, frame.requested, cleared)
    });
    let mut grow = None;
    match fit {
        Some(SlotFit::Keep) => {}
        Some(SlotFit::Grow) => {
            grow = grow_slot(gpu, state, frame, inputs.budget_bytes, index_count)?;
        }
        None | Some(SlotFit::Rebuild) => {
            state.release(id);
            let Some(slot) = admit(gpu, state, frame, inputs.budget_bytes)? else {
                return Ok(None);
            };
            state.slots.insert(id, slot);
        }
    }
    let slot = state.slots.get_mut(&id).expect("admitted above");
    sync_children(gpu, &mut state.pool, slot, &frame.children, planar)?;
    for (entry, child) in slot.children.iter_mut().zip(&frame.children) {
        if let (Some(existing), Some(child)) = (entry.as_mut(), child) {
            if !refresh_child(gpu, existing, child, planar)? {
                if let Some(dropped) = entry.take() {
                    dropped.slot.pool.release(&mut state.pool);
                }
            }
        }
    }
    if slot.clear_generation != frame.clear_generation {
        slot.clear_generation = frame.clear_generation;
        slot.main.needs_clear = true;
        for child in slot.children.iter_mut().flatten() {
            child.slot.needs_clear = true;
        }
    }

    slot.main.program.update(gpu, &program, effect)?;
    slot.main.effect = Arc::clone(effect);
    let local = if effect.lifecycle.local { 1.0 } else { 0.0 };
    let emitter_position = frame.position.extend(local).to_array();
    let sheet = compiled_sheet_grid(effect);
    let sheet_words = |sheet: Option<(u32, u32)>| sheet.map_or([0; 4], |(c, r)| [c, r, 0, 0]);
    slot.main.update_draw(
        gpu,
        GpuDrawEmitter {
            position: emitter_position,
            rotation: frame.rotation.to_array(),
            sheet: sheet_words(sheet),
        },
    )?;
    for child in slot.children.iter_mut().flatten() {
        let sheet = compiled_sheet_grid(&child.slot.effect);
        child.slot.update_draw(
            gpu,
            GpuDrawEmitter {
                position: [0.0; 4],
                rotation: Quat::IDENTITY.to_array(),
                sheet: sheet_words(sheet),
            },
        )?;
    }
    slot.mesh = spawn_mesh.map(|(mesh, _)| mesh);
    let plan = &frame.plan;
    slot.ensure_records(gpu, plan.records.len() as u32)?;
    if !plan.records.is_empty() {
        gpu.write_buffer(&slot.records, 0, bytemuck::cast_slice(&plan.records))?;
    }
    if !plan.is_empty() {
        slot.last_frame = plan.frame;
    }

    let ring = &mut state.ring;
    let capacity = slot.capacity();
    // Above a lowered cap the pool drains: nothing spawns until fewer live.
    let limit = frame.requested.min(capacity);
    let mut script = SlotScript {
        id,
        frame: plan.frame,
        step_deltas: plan.steps.iter().map(|step| step.dt).collect(),
        child_dt: slot
            .children
            .iter()
            .enumerate()
            .filter(|(_, child)| child.is_some())
            .map(|(index, _)| {
                plan.children
                    .iter()
                    .find(|step| step.index == index)
                    .map_or(0.0, |step| step.dt)
            })
            .reduce(f32::min)
            .unwrap_or_else(|| plan.steps.iter().map(|step| step.dt).sum()),
        clear: None,
        steps: Vec::with_capacity(plan.steps.len()),
        children: Vec::new(),
        sorts: Vec::new(),
        clear_events: None,
        released: false,
        draws: Vec::new(),
        grow,
    };
    if std::mem::take(&mut slot.main.needs_clear) {
        script.clear = Some(ring.push(&clear_step(capacity, index_count)));
        if slot.events_capacity > 0 {
            script.clear_events = Some(EVENT_KINDS * 4);
        }
    }
    for step in &plan.steps {
        let offset = ring.push(&main_step(
            plan,
            step,
            effect,
            (capacity, limit),
            index_count,
        ));
        script.steps.push((offset, step.spawn.min(limit)));
    }
    if !plan.steps.is_empty() && slot.events_capacity > 0 {
        script.clear_events.get_or_insert(8);
    }
    for step in &plan.children {
        let Some(Some(child)) = slot.children.get_mut(step.index) else {
            continue;
        };
        let child_capacity = child.slot.capacity();
        let child_indices = child_index_counts.get(step.index).copied().unwrap_or(0);
        let clear = std::mem::take(&mut child.slot.needs_clear)
            .then(|| ring.push(&clear_step(child_capacity, child_indices)));
        let offset = ring.push(&child_step(step, child_capacity, child_indices));
        let threads = slot
            .events_capacity
            .saturating_mul(step.count)
            .min(child_capacity)
            .min(step.spawn);
        script.children.push(ChildScript {
            index: step.index,
            clear,
            step: Some((offset, threads)),
        });
        script.released = true;
    }
    for (index, entry) in slot.children.iter_mut().enumerate() {
        let Some(child) = entry else {
            continue;
        };
        if std::mem::take(&mut child.slot.needs_clear) {
            let child_indices = child_index_counts.get(index).copied().unwrap_or(0);
            script.children.push(ChildScript {
                index,
                clear: Some(ring.push(&clear_step(child.slot.capacity(), child_indices))),
                step: None,
            });
        }
    }

    let capture = plan.steps.iter().rev().find(|step| step.capture);
    let collision = match (capture, inputs.cameras.depth(id.dimension)) {
        (Some(step), Some(camera)) => depth_collision_step(effect, frame, slot, step.dt, camera),
        _ => None,
    };
    update_collision(gpu, slot, collision)?;

    if frame.drawn {
        let camera = inputs.cameras.sort_position(id.dimension);
        if let Some(mode) = sort_mode(effect.render.sort).filter(|_| slot.main.layout().sorted) {
            let count = slot.main.layout().sort_count();
            script.sorts.push(SortScript {
                pool: None,
                offsets: push_sort(ring, count, mode, camera, emitter_position, frame.rotation),
            });
        }
        script.draws.push(GpuDrawItem {
            id,
            sub: None,
            effect: Arc::clone(effect),
            shape: GpuDrawShape::of(effect),
            position: frame.position,
            sorting_order: frame.sorting_order,
        });
        for (index, child) in slot.children.iter().enumerate() {
            let Some(child) = child else {
                continue;
            };
            let child_effect = &child.slot.effect;
            let sorted = child.slot.layout().sorted;
            if let Some(mode) = sort_mode(child_effect.render.sort).filter(|_| sorted) {
                let count = child.slot.layout().sort_count();
                script.sorts.push(SortScript {
                    pool: Some(index),
                    offsets: push_sort(ring, count, mode, camera, [0.0; 4], Quat::IDENTITY),
                });
            }
            script.draws.push(GpuDrawItem {
                id,
                sub: Some(index as u32),
                effect: Arc::clone(child_effect),
                shape: GpuDrawShape::of(child_effect),
                position: frame.position,
                sorting_order: frame.sorting_order,
            });
        }
    }
    Ok(Some(script))
}
