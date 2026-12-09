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
            || !emitter_on_camera_layers(world, item.id.entity, mask) {
            continue;
        }
        let Some(slot) = state.slots.get(&item.id) else {
            continue;
        };
        let sub = item.sub.map(|sub| sub as usize);
        let pool = match sub {
            None => &slot.main,
            Some(index) => match slot.children.get(index) {
                Some(Some(child)) => &child.slot,
                _ => continue,
            },
        };
        let Some(mode) = sort_mode(item.effect.render.sort).filter(|_| pool.layout().sorted) else {
            continue;
        };
        let Some(draw) = pool.draw_uploaded else {
            continue;
        };
        let offsets = push_sort(
            &mut state.ring,
            pool.layout().sort_layout(),
            mode,
            camera,
            draw.position,
            Quat::from_array(draw.rotation),
        );
        work.push((item.id, sub, offsets));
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
            label: Some("acacia.particles.gpu.output_sort"), timestamp_writes: None,
        });
        for (id, sub, offsets) in &work {
            let Some(slot) = state.slots.get(id) else {
                continue;
            };
            let pool = match sub {
                None => &slot.main,
                Some(index) => match slot.children.get(*index) {
                    Some(Some(child)) => &child.slot,
                    _ => continue,
                },
            };
            encode_pool_sort(&mut pass, &state.pipelines, pool, offsets);
        }
    }
    gpu.submit(encoder.finish())?;
    Ok(())
}
