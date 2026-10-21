// ---------------------------------------------------------------------------
// The per-frame executor: one encoder, one submission
// ---------------------------------------------------------------------------

/// Threads per workgroup of every particle kernel.
const WORKGROUP_SIZE: u32 = 64;

fn workgroups(threads: u32) -> u32 {
    threads.div_ceil(WORKGROUP_SIZE)
}

/// Run every collected emitter's frame on the device: reconcile the slots,
/// record each slot's work, upload the ring, bind, encode, submit, and
/// publish the draws.
fn run_frames(
    world: &mut World,
    gpu: &GpuDevice,
    state: &mut GpuParticleState,
    frames: &[EmitterFrame],
    draws: &mut GpuDrawList,
) {
    let live: HashSet<GpuEmitterId> = frames.iter().map(|frame| frame.id).collect();
    let gone: Vec<GpuEmitterId> = state
        .slots
        .keys()
        .copied()
        .filter(|id| !live.contains(id))
        .collect();
    for id in gone {
        state.release(id);
    }
    state.rejected.retain(|id| live.contains(id));
    state.pool.tick_idle();
    state.frame += 1;
    if frames.is_empty() {
        return;
    }
    let budget_bytes = world
        .get_resource::<crate::budget::VfxBudget>()
        .map_or(crate::budget::DEFAULT_GPU_BUDGET_BYTES, |budget| {
            budget.gpu_budget_bytes
        });
    let cameras = FrameCameras::of(world);
    #[cfg(feature = "particles3d")]
    let mut mesh_cache = world
        .remove_resource::<MeshSampleDataCache>()
        .unwrap_or_default();
    #[cfg(not(feature = "particles3d"))]
    let mut mesh_cache = ();
    state.ring.begin();
    let mut scripts = Vec::with_capacity(frames.len());
    {
        let inputs = SlotInputs {
            world,
            budget_bytes,
            cameras,
        };
        for frame in frames {
            match prepare_slot(gpu, state, &mut mesh_cache, frame, &inputs) {
                Ok(Some(script)) => scripts.push(script),
                Ok(None) => {}
                Err(error) => {
                    tracing::warn!(%error, entity = ?frame.id.entity, "failed to prepare a GPU particle emitter");
                    state.release(frame.id);
                }
            }
        }
    }
    #[cfg(feature = "particles3d")]
    world.insert_resource(mesh_cache);
    scripts.retain(|script| state.slots.contains_key(&script.id));
    if scripts.is_empty() {
        return;
    }
    if let Err(error) = state
        .ring
        .upload(gpu)
        .and_then(|()| bind_slots(gpu, state, scripts.iter().map(|script| script.id)))
    {
        tracing::warn!(%error, "failed to bind the GPU particle frame");
        return;
    }
    match encode_frame(gpu, state, &scripts) {
        Ok(()) => {
            for script in scripts {
                if let Some(emitter) = emitter_mut(world, script.id) {
                    emitter.record_execution(script.frame, &script.step_deltas, script.child_dt);
                }
                if let Some(grow) = script.grow {
                    grow.release(&mut state.pool);
                }
                draws.items.extend(script.draws);
            }
        }
        Err(error) => tracing::warn!(%error, "failed to run the GPU particle frame"),
    }
}

/// (Re)build the bind groups of every slot that runs or draws this frame.
fn bind_slots(
    gpu: &GpuDevice,
    state: &mut GpuParticleState,
    ids: impl IntoIterator<Item = GpuEmitterId>,
) -> Result<(), GpuError> {
    let shared = SlotBindings {
        layouts: &state.pipelines.layouts,
        ring: &state.ring,
        no_events: &state.no_events,
        no_mesh: &state.no_mesh,
    };
    for id in ids {
        let Some(slot) = state.slots.get_mut(&id) else {
            continue;
        };
        let mesh = slot
            .mesh
            .and_then(|mesh| state.spawn_meshes.get(&mesh))
            .map_or(&state.no_mesh, |mesh| &mesh.buffer);
        let key = BindKey {
            records: slot.records.copy,
            mesh: slot.mesh,
            ..BindKey::default()
        };
        let role = PoolRole::Main {
            records: &slot.records.buffer,
            events: &slot.events,
            mesh,
        };
        slot.main.ensure_bind_groups(gpu, &shared, role, key)?;
        for child in slot.children.iter_mut().flatten() {
            let role = PoolRole::Child {
                events: &slot.events,
            };
            child
                .slot
                .ensure_bind_groups(gpu, &shared, role, BindKey::default())?;
        }
    }
    Ok(())
}

fn dispatch(
    pass: &mut acacia_gpu::api::ComputePass<'_>,
    pipeline: &acacia_gpu::api::ComputePipeline,
    group: &acacia_gpu::api::BindGroup,
    offset: u32,
    threads: u32,
) {
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, group, &[offset]);
    pass.dispatch_workgroups(workgroups(threads), 1, 1);
}

/// One step of a pool: simulate, then rebuild its alive and free lists.
fn run_step(
    pass: &mut acacia_gpu::api::ComputePass<'_>,
    pipelines: &VfxGpuPipelines,
    groups: &PoolBindGroups,
    offset: u32,
    capacity: u32,
) {
    dispatch(pass, &pipelines.sim, &groups.sim, offset, capacity);
    dispatch(pass, &pipelines.compact_reset, &groups.compact, offset, 1);
    dispatch(pass, &pipelines.compact, &groups.compact, offset, capacity);
}

/// Encode one slot's steps and its sub-emitters' releases and steps.
fn encode_slot(
    pass: &mut acacia_gpu::api::ComputePass<'_>,
    pipelines: &VfxGpuPipelines,
    slot: &GpuEmitterSlot,
    script: &SlotScript,
) {
    let Some(groups) = slot.main.groups() else {
        return;
    };
    let capacity = slot.capacity();
    if let Some(grow) = &script.grow {
        // The moved particles' alive and free lists, before anything spawns.
        dispatch(
            pass,
            &pipelines.compact_reset,
            &groups.compact,
            grow.compact,
            1,
        );
        dispatch(
            pass,
            &pipelines.compact,
            &groups.compact,
            grow.compact,
            capacity,
        );
    }
    if let Some(offset) = script.clear {
        dispatch(
            pass,
            &pipelines.compact_clear,
            &groups.compact,
            offset,
            capacity,
        );
    }
    for &(offset, spawn) in &script.steps {
        if let Some(spawn_group) = groups.spawn.as_ref().filter(|_| spawn > 0) {
            dispatch(pass, &pipelines.spawn, spawn_group, offset, spawn);
            dispatch(pass, &pipelines.spawn_commit, spawn_group, offset, 1);
        }
        run_step(pass, pipelines, groups, offset, capacity);
    }
    for child in &script.children {
        let Some(Some(pool)) = slot.children.get(child.index) else {
            continue;
        };
        let Some(groups) = pool.slot.groups() else {
            continue;
        };
        let capacity = pool.slot.capacity();
        if let Some(offset) = child.clear {
            dispatch(
                pass,
                &pipelines.compact_clear,
                &groups.compact,
                offset,
                capacity,
            );
        }
        let Some((offset, threads)) = child.step else {
            continue;
        };
        if let Some(release) = groups.release.as_ref().filter(|_| threads > 0) {
            dispatch(pass, &pipelines.release, release, offset, threads);
            dispatch(pass, &pipelines.release_commit, release, offset, 1);
        }
        run_step(pass, pipelines, groups, offset, capacity);
    }
}

/// Encode one slot's draw-order sorts.
fn encode_sorts(
    pass: &mut acacia_gpu::api::ComputePass<'_>,
    pipelines: &VfxGpuPipelines,
    slot: &GpuEmitterSlot,
    script: &SlotScript,
) {
    for sort in &script.sorts {
        let pool = match sort.pool {
            None => &slot.main,
            Some(index) => match slot.children.get(index) {
                Some(Some(child)) => &child.slot,
                _ => continue,
            },
        };
        encode_pool_sort(pass, pipelines, pool, &sort.offsets);
    }
}

fn encode_pool_sort(
    pass: &mut acacia_gpu::api::ComputePass<'_>,
    pipelines: &VfxGpuPipelines,
    pool: &PoolSlot,
    offsets: &[u32],
) {
    let Some(group) = pool.groups.as_ref().and_then(|groups| groups.sort.as_ref()) else {
        return;
    };
    let Some((&keys, passes)) = offsets.split_first() else {
        return;
    };
    let count = pool.layout().sort_count();
    dispatch(pass, &pipelines.sort_keys, group, keys, count);
    for &offset in passes {
        dispatch(pass, &pipelines.sort_step, group, offset, count);
    }
    dispatch(pass, &pipelines.sort_write, group, keys, count);
}

/// Encode and submit the frame, with an alive readback when one is due.
fn encode_frame(
    gpu: &GpuDevice,
    state: &mut GpuParticleState,
    scripts: &[SlotScript],
) -> Result<(), GpuError> {
    let slot = |id: GpuEmitterId| state.slots.get(&id);
    let mut encoder = gpu.create_command_encoder(&acacia_gpu::api::CommandEncoderDescriptor {
        label: Some("acacia.particles.gpu.frame"),
    });
    for script in scripts {
        if let (Some(slot), Some(grow)) = (slot(script.id), script.grow.as_ref()) {
            grow.encode(&mut encoder, slot);
        }
    }
    for script in scripts {
        if let (Some(slot), Some(bytes)) = (slot(script.id), script.clear_events) {
            encoder.clear_buffer(&slot.events, 0, Some(bytes));
        }
    }
    {
        let mut pass = encoder.begin_compute_pass(&acacia_gpu::api::ComputePassDescriptor {
            label: Some("acacia.particles.gpu.simulate"),
            timestamp_writes: None,
        });
        for script in scripts {
            if let Some(slot) = slot(script.id) {
                encode_slot(&mut pass, &state.pipelines, slot, script);
            }
        }
    }
    // The release above consumed the collisions the previous frame's depth
    // pass recorded; this frame's pass records afresh.
    for script in scripts.iter().filter(|script| script.released) {
        if let Some(slot) = slot(script.id) {
            encoder.clear_buffer(&slot.events, 8, Some(4));
        }
    }
    if scripts.iter().any(|script| !script.sorts.is_empty()) {
        let mut pass = encoder.begin_compute_pass(&acacia_gpu::api::ComputePassDescriptor {
            label: Some("acacia.particles.gpu.sort"),
            timestamp_writes: None,
        });
        for script in scripts {
            if let Some(slot) = slot(script.id) {
                encode_sorts(&mut pass, &state.pipelines, slot, script);
            }
        }
    }
    let readback = if state.readback.due(state.frame) {
        copy_alive_counts(gpu, &mut encoder, state, scripts)?
    } else {
        None
    };
    let submission = gpu.submit(encoder.finish())?;
    #[cfg(not(target_arch = "wasm32"))]
    if let Some((staging, bytes, entries)) = readback {
        state
            .readback
            .submit(gpu, staging, bytes, submission, entries);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (readback, submission);
    Ok(())
}

/// Copy every executed pool's live count into a fresh staging buffer.
fn copy_alive_counts(
    gpu: &GpuDevice,
    encoder: &mut acacia_gpu::api::CommandEncoder,
    state: &GpuParticleState,
    scripts: &[SlotScript],
) -> Result<Option<(acacia_gpu::api::Buffer, u64, Vec<ReadbackEntry>)>, GpuError> {
    let mut entries = Vec::new();
    let mut pools: Vec<&acacia_gpu::api::Buffer> = Vec::new();
    for script in scripts {
        let Some(slot) = state
            .slots
            .get(&script.id)
            .filter(|slot| slot.last_frame > 0)
        else {
            continue;
        };
        let children: Vec<&acacia_gpu::api::Buffer> = slot
            .children
            .iter()
            .flatten()
            .map(|child| &*child.slot.pool.indirect)
            .collect();
        entries.push(ReadbackEntry {
            id: script.id,
            clear_generation: slot.clear_generation,
            frame: slot.last_frame,
            children: children.len() as u32,
        });
        pools.push(&*slot.main.pool.indirect);
        pools.extend(children);
    }
    if pools.is_empty() {
        return Ok(None);
    }
    let bytes = pools.len() as u64 * 4;
    let staging = gpu.create_buffer(&acacia_gpu::api::BufferDescriptor {
        label: Some("acacia.particles.gpu.alive_readback"),
        size: bytes,
        usage: acacia_gpu::api::BufferUsages::MAP_READ | acacia_gpu::api::BufferUsages::COPY_DST,
    })?;
    for (index, indirect) in pools.into_iter().enumerate() {
        // `instance_count`, the pool's live particles after the frame.
        encoder.copy_buffer_to_buffer(indirect, 4, &staging, index as u64 * 4, 4);
    }
    Ok(Some((staging, bytes, entries)))
}
