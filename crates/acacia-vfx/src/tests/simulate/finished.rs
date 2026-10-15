// ---------------------------------------------------------------------------
// Finishing through the ECS system: events name their emitter, the finished
// event fires once, and the finished action runs
// ---------------------------------------------------------------------------

/// Spawn an emitter that emits `count` particles into a stopped emitter, so it
/// finishes once they die, with `action` to run when it does.
#[cfg(feature = "particles3d")]
fn spawn_finishing_emitter_3d(
    world: &mut World,
    effect_id: AssetId,
    count: u32,
    action: FinishedAction,
) -> Entity {
    let entity = spawn_emitter_3d(world, effect_id, Vec3::ZERO);
    let emitter = world
        .get_component_mut::<CpuParticleSystem3D>(entity)
        .expect("emitter component");
    emitter.stop_with(crate::emitter::StopBehavior::StopEmittingAndClear);
    emitter.finished_action = action;
    emitter.emit(count);
    entity
}

#[cfg(feature = "particles3d")]
fn run_simulate_3d_with_commands(world: &mut World) {
    let mut system = particle_simulate_3d::<CpuParticleSystem3D>.into_system();
    system.initialize(world);
    system.run(world);
    system.flush_commands(world);
    // Publish this run's events to readers, as the frame boundary does.
    world.swap_events();
}

#[test]
#[cfg(feature = "particles3d")]
fn simulate_3d_names_the_emitter_in_its_events_and_reports_it_finished() {
    let id = AssetId::new();
    let mut effect = point_effect(0.0, DT);
    effect.events.death = true;
    let mut world = world_3d(id, &effect);
    let entity = spawn_finishing_emitter_3d(&mut world, id, 2, FinishedAction::None);

    // The particles spawn and live exactly one step.
    run_simulate_3d_with_commands(&mut world);
    let deaths = world
        .read_events::<ParticleDeathEvent>()
        .expect("registered")
        .to_vec();
    assert_eq!(deaths.len(), 2);
    for death in &deaths {
        assert_eq!(death.emitter, entity);
        assert_eq!(death.dimension, ParticleDimension::D3);
    }
    assert!(world
        .read_events::<ParticleSystemFinishedEvent>()
        .expect("registered")
        .is_empty());

    run_simulate_3d_with_commands(&mut world);
    let finished = world
        .read_events::<ParticleSystemFinishedEvent>()
        .expect("registered")
        .to_vec();
    assert_eq!(
        finished,
        [ParticleSystemFinishedEvent::new(
            entity,
            ParticleDimension::D3
        )]
    );
    assert_eq!(
        emitter_3d(&world, entity).state(),
        crate::emitter::EmitterState::Stopped
    );
    assert!(
        world.is_alive(entity),
        "FinishedAction::None keeps the node"
    );
}

#[test]
#[cfg(feature = "particles3d")]
fn simulate_3d_destroys_a_finished_emitter_that_asks_for_it() {
    let id = AssetId::new();
    let effect = point_effect(0.0, DT);
    let mut world = world_3d(id, &effect);
    let entity = spawn_finishing_emitter_3d(&mut world, id, 1, FinishedAction::Destroy);
    run_simulate_3d_with_commands(&mut world);
    assert!(world.is_alive(entity));
    run_simulate_3d_with_commands(&mut world);
    assert!(!world.is_alive(entity));
}

#[test]
#[cfg(feature = "particles3d")]
fn simulate_3d_deactivates_a_finished_emitter_that_asks_for_it() {
    let id = AssetId::new();
    let effect = point_effect(0.0, DT);
    let mut world = world_3d(id, &effect);
    let entity = spawn_finishing_emitter_3d(&mut world, id, 1, FinishedAction::Disable);
    run_simulate_3d_with_commands(&mut world);
    run_simulate_3d_with_commands(&mut world);
    assert!(world.is_alive(entity));
    assert!(!world.is_active_in_hierarchy(entity));
}
