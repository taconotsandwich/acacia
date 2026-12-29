use std::collections::HashSet;

use acacia_ecs::world::World;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::keyed_sort::KeyedSortLayout;

use crate::emitter::ParticleBackend;
use crate::mesh_source::MeshSampleDataCache;

use super::compute::{EmitterFrame, FrameCameras, GpuEmitterId};
use super::cpu::{CpuDeviceState, CpuSortScript, CpuStaging, prepare_cpu_frames};
use super::pipelines::VfxGpuPipelines;
#[cfg(not(target_arch = "wasm32"))]
use super::readback::submit_with_readback;
use super::registry::emitter_mut;
use super::schedule::{SlotInputs, SlotScript, prepare_slot};
use super::slot::{BindKey, GpuEmitterSlot, PoolBindGroups, PoolRole, PoolSlot, SlotBindings};
use super::state::{GpuDrawList, GpuParticleState};

// ---------------------------------------------------------------------------
// The per-frame executor: one encoder, one submission
// ---------------------------------------------------------------------------

/// Threads per workgroup of every particle kernel.
pub(super) const WORKGROUP_SIZE: u32 = 64;

pub(super) fn workgroups(threads: u32) -> u32 {
    threads.div_ceil(WORKGROUP_SIZE)
}

/// Run every collected emitter's frame on the device: reconcile the slots,
/// record each slot's work, upload the ring, bind, encode, submit, and
/// publish the draws.
pub(super) fn run_frames(
    world: &mut World,
    gpu: &GpuDevice,
    state: &mut GpuParticleState,
    frames: &[EmitterFrame],
    staging: &CpuStaging,
    draws: &mut GpuDrawList,
) {
    let live: HashSet<GpuEmitterId> = frames.iter().map(|frame| frame.id).collect();
    let gone: Vec<GpuEmitterId> = state.slots.keys().copied().filter(|id| !live.contains(id)).collect();
    for id in gone {
        state.release(id);
    }
    let live_cpu: HashSet<GpuEmitterId> = staging.jobs.iter().map(|job| job.id).collect();
    let gone_cpu: Vec<GpuEmitterId> = state
        .cpu
        .slots
        .keys()
        .copied()
        .filter(|id| !live_cpu.contains(id))
        .collect();
    for id in gone_cpu {
        if let Some(slot) = state.cpu.slots.remove(&id) {
            slot.release(&mut state.pool);
        }
    }
    state.rejected.retain(|id| live.contains(id));
    state.pool.tick_idle();
    #[cfg(not(target_arch = "wasm32"))]
    {
        state.readback.frame += 1;
    }
    if frames.is_empty() && !staging.has_draws() {
        return;
    }
    let budget_bytes = world
        .get_resource::<crate::budget::VfxBudget>()
        .map_or(crate::budget::DEFAULT_GPU_BUDGET_BYTES, |budget| {
            budget.gpu_budget_bytes
        });
    let cameras = FrameCameras::of(world);
    let mut mesh_cache = world.remove_resource::<MeshSampleDataCache>().unwrap_or_default();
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
    world.insert_resource(mesh_cache);
    scripts.retain(|script| state.slots.contains_key(&script.id));
    let mut cpu_sorts = Vec::new();
    {
        let mut cpu_state = CpuDeviceState {
            pool: &mut state.pool,
            ring: &mut state.ring,
            cpu: &mut state.cpu,
            meshes: &mut state.draw_meshes,
        };
        prepare_cpu_frames(
            world,
            gpu,
            &mut cpu_state,
            &staging.jobs,
            cameras,
            draws,
            &mut cpu_sorts,
        );
    }

    if scripts.is_empty() && staging.jobs.is_empty() {
        return;
    }
    let cpu_ids = staging
        .jobs
        .iter()
        .filter(|job| job.main.is_some() || !job.children.is_empty())
        .map(|job| job.id);
    if let Err(error) = state
        .ring
        .upload(gpu)
        .and_then(|()| bind_slots(gpu, state, scripts.iter().map(|script| script.id).chain(cpu_ids)))
    {
        tracing::warn!(%error, "failed to bind the GPU particle frame");
        return;
    }
    match encode_frame(world, gpu, state, &scripts, &cpu_sorts) {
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
pub(super) fn bind_slots(
    gpu: &GpuDevice,
    state: &mut GpuParticleState,
    ids: impl IntoIterator<Item = GpuEmitterId>,
) -> Result<(), GpuError> {
    let shared = SlotBindings {
        layouts: &state.pipelines.layouts,
        keyed_sort: &state.pipelines.keyed_sort,
        ring: &state.ring,
        no_events: &state.no_events,
        no_mesh: &state.no_mesh,
    };
    for id in ids {
        match id.backend {
            ParticleBackend::Gpu => {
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
                    let role = PoolRole::Child { events: &slot.events };
                    child.slot.ensure_bind_groups(gpu, &shared, role, BindKey::default())?;
                }
            }
            ParticleBackend::Cpu => {
                let Some(slot) = state.cpu.slots.get_mut(&id) else {
                    continue;
                };
                if let Some(main) = slot.main.as_mut() {
                    main.pool
                        .ensure_bind_groups(gpu, &shared, PoolRole::Cpu, BindKey::default())?;
                }
                for child in slot.children.iter_mut().flatten() {
                    child
                        .pool
                        .ensure_bind_groups(gpu, &shared, PoolRole::Cpu, BindKey::default())?;
                }
            }
        }
    }
    Ok(())
}

pub(super) fn dispatch(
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
    let (Some(sim), Some(compact)) = (&groups.sim, &groups.compact) else {
        return;
    };
    dispatch(pass, &pipelines.sim, sim, offset, capacity);
    dispatch(pass, &pipelines.compact_reset, compact, offset, 1);
    dispatch(pass, &pipelines.compact, compact, offset, capacity);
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
    let Some(compact) = groups.compact.as_ref() else {
        return;
    };
    let capacity = slot.capacity();
    if let Some(grow) = &script.grow {
        // The moved particles' alive and free lists, before anything spawns.
        dispatch(pass, &pipelines.compact_reset, compact, grow.compact, 1);
        dispatch(pass, &pipelines.compact, compact, grow.compact, capacity);
    }
    if let Some(offset) = script.clear {
        dispatch(pass, &pipelines.compact_clear, compact, offset, capacity);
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
        let Some(child_compact) = groups.compact.as_ref() else {
            continue;
        };
        let capacity = pool.slot.capacity();
        if let Some(offset) = child.clear {
            dispatch(pass, &pipelines.compact_clear, child_compact, offset, capacity);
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

pub(super) fn encode_pool_sort(
    pass: &mut acacia_gpu::api::ComputePass<'_>,
    pipelines: &VfxGpuPipelines,
    pool: &PoolSlot,
    offsets: &[u32],
) {
    let Some(groups) = pool.groups().and_then(|groups| groups.sort.as_ref()) else {
        return;
    };
    let Some((&keys, passes)) = offsets.split_first() else {
        return;
    };
    let layout = KeyedSortLayout::new(pool.sort_count, 1);
    dispatch(pass, &pipelines.sort_keys, &groups.keys, keys, layout.count());
    pipelines.keyed_sort.encode(pass, &groups.passes, layout, passes);
    dispatch(pass, &pipelines.sort_write, &groups.keys, keys, layout.count());
}

/// Encode and submit the frame, with an alive readback when one is due.
fn encode_frame(
    world: &mut World,
    gpu: &GpuDevice,
    state: &mut GpuParticleState,
    scripts: &[SlotScript],
    cpu_sorts: &[CpuSortScript],
) -> Result<(), GpuError> {
    if scripts.is_empty() && cpu_sorts.is_empty() {
        return Ok(());
    }
    acacia_render::engine::profile_gpu_submission(world, gpu, |recorder| {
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
        if !scripts.is_empty() {
            recorder.begin_pass(&mut encoder, "vfx_gpu_simulate");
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
            recorder.end_pass(&mut encoder);
        }
        // The release above consumed the collisions the previous frame's depth
        // pass recorded; this frame's pass records afresh.
        for script in scripts.iter().filter(|script| script.released) {
            if let Some(slot) = slot(script.id) {
                encoder.clear_buffer(&slot.events, 8, Some(4));
            }
        }
        if !cpu_sorts.is_empty() || scripts.iter().any(|script| !script.sorts.is_empty()) {
            recorder.begin_pass(&mut encoder, "vfx_gpu_sort");
            {
                let mut pass = encoder.begin_compute_pass(&acacia_gpu::api::ComputePassDescriptor {
                    label: Some("acacia.particles.gpu.sort"),
                    timestamp_writes: None,
                });
                for script in scripts {
                    if let Some(slot) = slot(script.id) {
                        encode_sorts(&mut pass, &state.pipelines, slot, script);
                    }
                }
                for sort in cpu_sorts {
                    if let Some(pool) = state.pool_slot(sort.id, sort.sub.map(|i| i as u32)) {
                        encode_pool_sort(&mut pass, &state.pipelines, pool, &sort.offsets);
                    }
                }
            }
            recorder.end_pass(&mut encoder);
        }
        #[cfg(not(target_arch = "wasm32"))]
        let submission = if !scripts.is_empty() {
            submit_with_readback(gpu, encoder, state, scripts)?
        } else {
            gpu.submit(encoder.finish())?
        };
        #[cfg(target_arch = "wasm32")]
        let submission = gpu.submit(encoder.finish())?;
        Ok((Some(submission), ()))
    })
}
