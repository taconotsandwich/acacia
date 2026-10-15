use super::*;

#[cfg(feature = "particles3d")]
type Emitter = GpuParticleSystem3D;
#[cfg(not(feature = "particles3d"))]
type Emitter = GpuParticleSystem2D;

fn identity(world: &World, entity: Entity) -> GpuEmitterId {
    GpuEmitterId {
        entity,
        dimension: Emitter::DIMENSION,
        instance: world
            .get_component::<Emitter>(entity)
            .unwrap()
            .core()
            .gpu
            .instance,
    }
}

#[test]
fn replacement_rejects_an_old_readback_and_has_a_different_pool_key() {
    let mut world = World::new();
    world.register_enableable_component::<Emitter>("GpuParticles");
    let entity = world.spawn();
    world.add_component(entity, Emitter::default());
    let old = identity(&world, entity);
    let entry = ReadbackEntry {
        id: old,
        frame: 100,
        clear_generation: 0,
        children: 0,
    };
    // Replacement happens entirely between executor passes.
    world.remove_component::<Emitter>(entity);
    let effect = CompiledEffect::compile(&crate::test_support::rate_effect(0.0, 10.0));
    let inputs = || {
        crate::simulate::StepInputs::standalone(crate::space::EmitterTransform::default(), 1, 100)
    };
    let mut replacement = Emitter::default();
    replacement.emit(1);
    replacement.simulate_compiled(&effect, 0.1, inputs());
    replacement.stop();
    world.add_component(entity, replacement);
    let current = identity(&world, entity);
    assert_ne!(old, current);
    let occupied = HashSet::from([old]);
    assert!(
        !occupied.contains(&current),
        "replacement cannot reuse the old slot"
    );
    for (id, sample) in samples(&[entry], &[0]) {
        assert!(emitter_mut(&mut world, id).is_none());
        if let Some(emitter) = emitter_mut(&mut world, id) {
            emitter.record_sample(sample);
        }
    }
    assert!(world
        .get_component::<Emitter>(entity)
        .unwrap()
        .core()
        .gpu
        .sample
        .is_none());
    let replacement = world.get_component_mut::<Emitter>(entity).unwrap();
    replacement.simulate_compiled(&effect, 0.1, inputs());
    assert_eq!(
        replacement.state(),
        EmitterState::Finishing,
        "an old zero sample must not finish the replacement's live particle"
    );
}

#[test]
fn clear_rejects_readbacks_and_drops_queued_device_work() {
    let mut emitter = Emitter::default();
    let old_generation = emitter.clear_generation();
    let effect = crate::test_support::rate_effect(100.0, 10.0);
    let compiled = CompiledEffect::compile(&effect);
    let inputs =
        crate::simulate::StepInputs::standalone(crate::space::EmitterTransform::default(), 1, 100);
    emitter.simulate_compiled(&compiled, 0.1, inputs);
    assert!(!emitter.core().gpu.plan.is_empty());
    emitter.clear();
    assert!(emitter.take_gpu_plan().is_empty());
    emitter.record_gpu_sample(AliveSample {
        clear_generation: old_generation,
        frame: 100,
        alive: 0,
        children: 0,
    });
    assert!(emitter.core().gpu.sample.is_none());
    emitter.record_gpu_sample(AliveSample {
        clear_generation: emitter.clear_generation(),
        frame: 1,
        alive: 4,
        children: 2,
    });
    assert_eq!(emitter.particle_count(), 4);
}

#[test]
fn cloning_and_deserializing_create_fresh_gpu_instances() {
    let emitter = Emitter::default();
    let clone = emitter.clone();
    let restored: Emitter =
        serde_json::from_value(serde_json::to_value(&emitter).unwrap()).unwrap();
    assert_ne!(emitter.core().gpu.instance, clone.core().gpu.instance);
    assert_ne!(emitter.core().gpu.instance, restored.core().gpu.instance);
}

#[test]
fn a_plan_the_executor_could_not_submit_releases_its_reservation() {
    let mut emitter = Emitter::default();
    let effect = CompiledEffect::compile(&crate::test_support::rate_effect(100.0, 10.0));
    let inputs =
        crate::simulate::StepInputs::standalone(crate::space::EmitterTransform::default(), 1, 100);
    emitter.simulate_compiled(&effect, 0.1, inputs);
    let plan = emitter.take_gpu_plan();
    assert_eq!(emitter.core().budget_count(), 10);
    emitter.return_gpu_plan(plan);
    assert_eq!(emitter.core().budget_count(), 0);
}

#[test]
fn an_unsimulated_system_discards_pending_work_but_keeps_executed_particles_charged() {
    let mut emitter = Emitter::default();
    let effect = CompiledEffect::compile(&crate::test_support::rate_effect(100.0, 10.0));
    let inputs = || {
        crate::simulate::StepInputs::standalone(crate::space::EmitterTransform::default(), 1, 100)
    };
    emitter.simulate_compiled(&effect, 0.1, inputs());
    let plan = emitter.take_gpu_plan();
    emitter.record_gpu_execution(plan.frame, &[0.1], 0.1);
    emitter.return_gpu_plan(plan);
    emitter.simulate_compiled(&effect, 0.1, inputs());
    assert_eq!(emitter.core().budget_count(), 20);
    // Disabled, inactive and unplaced systems all use this synchronization.
    emitter.sync_unsimulated(&effect, None);
    assert!(emitter.take_gpu_plan().is_empty());
    assert_eq!(emitter.core().budget_count(), 10);
}
