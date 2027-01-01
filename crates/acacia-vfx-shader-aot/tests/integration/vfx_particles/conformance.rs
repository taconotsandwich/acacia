use acacia_core::Vector3;
use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use acacia_app::FrameExecution;
use acacia_vfx::{Burst, SubEmitterDesc, SubEmitterEventDesc, VfxBudget};

use super::*;

#[test]
fn skipped_gpu_submissions_keep_live_particles_finishing_until_execution_resumes() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = library(&gpu);
    let mut effect = fountain(SimulationSpace::World);
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(0.25);
    let (mut app, entity) = fixture(
        &gpu,
        &shaders,
        &effect,
        ParticleBackend::Gpu,
        WorldTransform3D::identity(),
    );
    acacia_vfx::engine::set_gpu_particle_readback(&mut app.world, false);
    {
        let mut emitter = app.world.get_component_mut::<GpuParticleSystem3D>(entity).unwrap();
        emitter.stop();
        emitter.emit(5);
    }
    step(&mut app);
    for _ in 0..60 {
        acacia_app::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>())
            .advance_seconds_before_schedule(DT);
        app.run_frame(FrameExecution::UpdateOnly);
    }
    assert_eq!(
        app.world.get_component::<GpuParticleSystem3D>(entity).unwrap().state(),
        ParticleSystemState::Finishing
    );
    assert_eq!(
        acacia_particles3d::engine::read_gpu_particles(&app.world, entity)
            .unwrap()
            .len(),
        5
    );
    for _ in 0..30 {
        step(&mut app);
    }
    assert_eq!(
        app.world.get_component::<GpuParticleSystem3D>(entity).unwrap().state(),
        ParticleSystemState::Stopped
    );
}

#[test]
fn turning_readbacks_off_after_a_live_sample_still_allows_gpu_completion() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = library(&gpu);
    let mut effect = fountain(SimulationSpace::World);
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(2.0);
    let (mut app, entity) = fixture(
        &gpu,
        &shaders,
        &effect,
        ParticleBackend::Gpu,
        WorldTransform3D::identity(),
    );
    {
        let mut emitter = app.world.get_component_mut::<GpuParticleSystem3D>(entity).unwrap();
        emitter.stop();
        emitter.emit(5);
    }
    let mut saw_live_sample = false;
    for _ in 0..60 {
        step(&mut app);
        acacia_particles3d::engine::read_gpu_particles(&app.world, entity).unwrap();
        if app
            .world
            .get_component::<GpuParticleSystem3D>(entity)
            .unwrap()
            .particle_count()
            > 0
        {
            saw_live_sample = true;
            break;
        }
    }
    assert!(saw_live_sample);
    acacia_vfx::engine::set_gpu_particle_readback(&mut app.world, false);
    for _ in 0..180 {
        step(&mut app);
    }
    assert_eq!(
        app.world.get_component::<GpuParticleSystem3D>(entity).unwrap().state(),
        ParticleSystemState::Stopped
    );
}

#[test]
fn global_budget_holds_across_gpu_frames_with_and_without_readbacks() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = library(&gpu);
    let mut effect = fountain(SimulationSpace::World);
    acacia_vfx::engine::effect::lifecycle_mut(&mut effect).max_particles = 1000;
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(3000.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(0.25);
    for readback in [false, true] {
        let (mut app, entity) = fixture(
            &gpu,
            &shaders,
            &effect,
            ParticleBackend::Gpu,
            WorldTransform3D::identity(),
        );
        app.world.insert_resource(VfxBudget::with_global_budget(100));
        acacia_vfx::engine::set_gpu_particle_readback(&mut app.world, readback);
        let mut peak = 0;
        let mut later_spawns = 0;
        for frame in 0..90 {
            step(&mut app);
            let particles = acacia_particles3d::engine::read_gpu_particles(&app.world, entity).unwrap();
            assert!(
                particles.len() <= 100,
                "readback {readback}, frame {frame}: {} live",
                particles.len()
            );
            peak = peak.max(particles.len());
            if frame > 30 {
                later_spawns += particles.iter().filter(|particle| particle.age <= DT).count();
            }
        }
        assert_eq!(peak, 100);
        assert!(
            later_spawns > 0,
            "expired reservations allow the looping effect to keep spawning"
        );
    }
}

#[test]
fn a_replaced_gpu_component_starts_with_an_empty_pool() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = library(&gpu);
    let mut effect = fountain(SimulationSpace::World);
    acacia_vfx::engine::effect::emission_mut(&mut effect).rate_over_time = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::initial_mut(&mut effect).lifetime = ParticleValue::constant(10.0);
    let (mut app, entity) = fixture(
        &gpu,
        &shaders,
        &effect,
        ParticleBackend::Gpu,
        WorldTransform3D::identity(),
    );
    let effect_ref = {
        let mut emitter = app.world.get_component_mut::<GpuParticleSystem3D>(entity).unwrap();
        emitter.emit(50);
        emitter.effect()
    };
    for _ in 0..4 {
        step(&mut app);
    }
    assert_eq!(
        acacia_particles3d::engine::read_gpu_particles(&app.world, entity)
            .unwrap()
            .len(),
        50
    );
    app.world.remove_component::<GpuParticleSystem3D>(entity);
    let mut replacement = GpuParticleSystem3D::from_ref(effect_ref);
    replacement
        .emit_with(2, ParticleEmitParams3D::new().with_position(Vector3::splat(90.0)))
        .unwrap();
    app.world.add_component(entity, replacement);
    step(&mut app);
    let particles = acacia_particles3d::engine::read_gpu_particles(&app.world, entity).unwrap();
    assert_eq!(particles.len(), 2);
    assert!(particles.iter().all(|particle| particle.position.x > 80.0));
}

#[test]
fn gpu_children_cannot_release_more_than_the_global_reservation() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let shaders = library(&gpu);
    let mut parent = fountain(SimulationSpace::World);
    acacia_vfx::engine::effect::emission_mut(&mut parent).rate_over_time = ParticleValue::constant(0.0);
    acacia_vfx::engine::effect::emission_mut(&mut parent).bursts = vec![Burst::once(0.0, 2)];
    acacia_vfx::engine::effect::initial_mut(&mut parent).lifetime = ParticleValue::constant(100.0);
    let (mut app, entity) = fixture(
        &gpu,
        &shaders,
        &parent,
        ParticleBackend::Gpu,
        WorldTransform3D::identity(),
    );
    let child_ref = app.world.get_component::<GpuParticleSystem3D>(entity).unwrap().effect();
    *acacia_vfx::engine::effect::sub_emitters_mut(&mut parent) =
        vec![SubEmitterDesc::new(SubEmitterEventDesc::Birth, child_ref, 10)];
    let parent_id = AssetId::new();
    let child_id = child_ref.id();
    app.world.resource_mut::<AssetServer>().add_catalog(
        acacia_loader::catalog::TomlCatalog::from_toml(&format!(
            r#"
schema = {FIXTURE_CATALOG_SCHEMA}
[[entries]]
asset_id = "{child_id}"
type_name = "acacia.vfx.particleeffect"
content_group = 0
offset = 0
compressed_size = 0
uncompressed_size = 0
keys = ["project://assets/child.acaciadata"]
"#
        ))
        .unwrap(),
    );
    let value = acacia_binary::to_value(&parent).unwrap();
    let handle = app
        .world
        .resource_mut::<AssetServer>()
        .load_from_bytes::<ParticleEffect>(parent_id, &encode_binary_value(&value).unwrap());
    app.world.resource_mut::<AssetServer>().process_dependencies();
    assert_eq!(
        handle.state(),
        AssetState::Loaded,
        "{:?}",
        acacia_loader::engine::handle_error(&handle)
    );
    app.world
        .get_component_mut::<GpuParticleSystem3D>(entity)
        .unwrap()
        .set_effect(AssetRef::new(parent_id));
    app.world.insert_resource(VfxBudget::with_global_budget(7));
    let mut observed_children = 0;
    for _ in 0..64 {
        step(&mut app);
        // Waiting for this submission also gives the readback worker its
        // device fence; its delayed sample reports both pools together.
        let particles = acacia_particles3d::engine::read_gpu_particles(&app.world, entity).unwrap();
        assert_eq!(particles.len(), 2);
        let emitter = app.world.get_component::<GpuParticleSystem3D>(entity).unwrap();
        let children = emitter.sub_emitter_particle_count();
        observed_children = observed_children.max(children);
        assert!(emitter.particle_count() + children <= 7);
    }
    assert_eq!(observed_children, 5);
}
