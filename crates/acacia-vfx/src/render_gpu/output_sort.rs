use acacia_ecs::world::World;
use acacia_gpu::{GpuDevice, GpuError};
use acacia_render::keyed_sort::KeyedSortLayout;
use glam::{Quat, Vec3};

use crate::emitter::ParticleBackend;
use crate::events::ParticleDimension;
use crate::gpu::sort_mode;
use crate::render::view::emitter_on_camera_layers;

use super::encode::{bind_slots, encode_pool_sort};
use super::schedule::push_sort;
use super::state::{GpuDrawList, GpuParticleState};

pub fn prepare_particle_draw_order(world: &mut World, dimension: ParticleDimension, camera: Vec3, mask: u32) {
    let Some(gpu) = world.get_resource::<GpuDevice>().map(|gpu| gpu.clone()) else {
        return;
    };
    let Some(mut state) = world.remove_resource::<GpuParticleState>() else {
        return;
    };
    if let Err(error) = sort_output(world, &gpu, &mut state, dimension, camera, mask) {
        tracing::warn!(%error, "failed to sort particles for the camera output");
    }
    world.insert_resource(state);
}

fn sort_output(
    world: &World,
    gpu: &GpuDevice,
    state: &mut GpuParticleState,
    dimension: ParticleDimension,
    camera: Vec3,
    mask: u32,
) -> Result<(), GpuError> {
    let Some(draws) = world.get_resource::<GpuDrawList>() else {
        return Ok(());
    };
    state.ring.begin();
    let mut work = Vec::new();
    for item in &draws.items {
        if item.id.dimension != dimension
            || item.effect.render.sort != crate::effect::SortMode::ByDistance
            || !emitter_on_camera_layers(world, item.id.entity, mask)
        {
            continue;
        }
        let Some(pool) = state.pool_slot(item.id, item.sub) else {
            continue;
        };
        let Some(mode) = sort_mode(item.effect.render.sort).filter(|_| pool.layout().sorted) else {
            continue;
        };
        let Some(draw) = pool.draw_uploaded else {
            continue;
        };
        let layout = KeyedSortLayout::new(pool.sort_count, 1);
        let offsets = push_sort(
            &mut state.ring,
            layout,
            mode,
            camera,
            draw.position,
            Quat::from_array(draw.rotation),
        );
        work.push((item.id, item.sub, offsets));
    }
    if work.is_empty() {
        return Ok(());
    }
    state.ring.upload(gpu)?;
    bind_slots(gpu, state, work.iter().map(|(id, _, _)| *id))?;
    let mut encoder = gpu.create_command_encoder(&acacia_gpu::api::CommandEncoderDescriptor {
        label: Some("acacia.particles.gpu.output_sort"),
    });
    {
        let mut pass = encoder.begin_compute_pass(&acacia_gpu::api::ComputePassDescriptor {
            label: Some("acacia.particles.gpu.output_sort"),
            timestamp_writes: None,
        });
        for (id, sub, offsets) in &work {
            if let Some(pool) = state.pool_slot(*id, *sub) {
                encode_pool_sort(&mut pass, &state.pipelines, pool, offsets);
            }
        }
    }
    for (id, sub, _) in &work {
        if id.backend == ParticleBackend::Cpu
            && let Some(slot) = state.cpu.slots.get_mut(id)
            && let Some(upload) = slot.pool_mut(sub.map(|i| i as usize))
        {
            upload.last_sort = None;
        }
    }
    gpu.submit(encoder.finish())?;
    Ok(())
}
