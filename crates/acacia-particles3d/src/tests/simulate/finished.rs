// ---------------------------------------------------------------------------
// Finishing through the ECS system: events name their emitter, the finished
// event fires once, and the finished action runs
// ---------------------------------------------------------------------------

/// Spawn an emitter that emits `count` particles into a stopped emitter, so it
/// finishes once they die, with `action` to run when it does.
fn spawn_finishing_emitter_3d(
    world: &mut World,
    effect_id: AssetId,
    count: u32,
    action: ParticleFinishedAction,
) -> Entity {
    let entity = spawn_emitter_3d(world, effect_id, Vec3::ZERO);
    let emitter = world
        .get_component_mut::<CpuParticleSystem3D>(entity)
        .expect("emitter component");
    emitter.stop_with(acacia_vfx::ParticleStopBehavior::StopEmittingAndClear);
    emitter.set_finished_action(action);
    emitter.emit(count);
    entity
}

fn run_simulate_3d_with_commands(world: &mut World) {
    let mut system = particle_simulate_3d::<CpuParticleSystem3D>.into_system();
    system.initialize(world);
    system.run(world);
    system.flush_commands(world);
    // Publish this run's events to readers, as the frame boundary does.
    world.swap_events();
}

#[test]
fn simulate_3d_names_the_emitter_in_its_events_and_reports_it_finished() {
    let id = AssetId::new();
    let mut effect = point_effect(0.0, DT);
    acacia_vfx::engine::effect::events_mut(&mut effect).death = true;
    let mut world = world_3d(id, &effect);
    let entity = spawn_finishing_emitter_3d(&mut world, id, 2, ParticleFinishedAction::None);

    // The particles spawn and live exactly one step.
    run_simulate_3d_with_commands(&mut world);
    let deaths = world
        .read_events::<ParticleDeathEvent3D>()
        .expect("registered")
        .to_vec();
    assert_eq!(deaths.len(), 2);
    for death in &deaths {
        assert_eq!(death.emitter, entity);
    }
    assert!(
        world
            .read_events::<ParticleSystemFinishedEvent3D>()
            .expect("registered")
            .is_empty()
    );

    run_simulate_3d_with_commands(&mut world);
    let finished = world
        .read_events::<ParticleSystemFinishedEvent3D>()
        .expect("registered")
        .to_vec();
    assert_eq!(finished, [ParticleSystemFinishedEvent3D::new(entity)]);
    assert_eq!(
        emitter_3d(&world, entity).state(),
        acacia_vfx::ParticleSystemState::Stopped
    );
    assert!(world.is_alive(entity), "ParticleFinishedAction::None keeps the node");
}

#[test]
fn simulate_3d_destroys_a_finished_emitter_that_asks_for_it() {
    let id = AssetId::new();
    let effect = point_effect(0.0, DT);
    let mut world = world_3d(id, &effect);
    let entity = spawn_finishing_emitter_3d(&mut world, id, 1, ParticleFinishedAction::Destroy);
    run_simulate_3d_with_commands(&mut world);
    assert!(world.is_alive(entity));
    run_simulate_3d_with_commands(&mut world);
    assert!(!world.is_alive(entity));
}

#[test]
fn simulate_3d_deactivates_a_finished_emitter_that_asks_for_it() {
    let id = AssetId::new();
    let effect = point_effect(0.0, DT);
    let mut world = world_3d(id, &effect);
    let entity = spawn_finishing_emitter_3d(&mut world, id, 1, ParticleFinishedAction::Disable);
    run_simulate_3d_with_commands(&mut world);
    run_simulate_3d_with_commands(&mut world);
    assert!(world.is_alive(entity));
    assert!(!world.is_active_in_hierarchy(entity));
}

#[test]
fn simulate_3d_respects_game_real_and_custom_clocks() {
    use acacia_core::ClockId;
    use acacia_vfx::engine::component_kit::ParticleSystemComponent;

    let id = AssetId::new();
    let effect = point_effect(RATE, 10.0);
    let mut world = world_3d(id, &effect);
    let cutscene = ClockId::new("cutscene").unwrap();
    {
        let mut time = Time::new();
        time.add_clock(cutscene).unwrap();
        time.set_clock_scale(cutscene, 2.0).unwrap();
        time.set_scale(0.0).unwrap();
        acacia_app::engine::TimeState::of_mut(&mut time).advance_seconds_before_schedule(DT);
        world.insert_resource(time);
    }

    let game_e = spawn_emitter_3d(&mut world, id, Vec3::ZERO);
    let real_e = spawn_emitter_3d(&mut world, id, Vec3::ZERO);
    let cutscene_e = spawn_emitter_3d(&mut world, id, Vec3::ZERO);
    world
        .get_component_mut::<CpuParticleSystem3D>(real_e)
        .unwrap()
        .set_clock(ClockId::REAL);
    world
        .get_component_mut::<CpuParticleSystem3D>(cutscene_e)
        .unwrap()
        .set_clock(cutscene);

    run_simulate_3d_with_commands(&mut world);

    assert_eq!(emitter_3d(&world, game_e).particle_count(), 0);
    assert_eq!(emitter_3d(&world, real_e).particle_count(), 25);
    assert_eq!(emitter_3d(&world, cutscene_e).particle_count(), 50);
}
