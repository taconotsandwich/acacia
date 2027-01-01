use acacia_loader::catalog::TOML_CATALOG_SCHEMA as FIXTURE_CATALOG_SCHEMA;

use super::*;
use crate::budget::VfxBudget;
use crate::effect::{SubEmitterDesc, SubEmitterEventDesc};
use crate::emitter::runtime::ParticleSystemComponent;
use crate::simulate::core::StepInputs;
use crate::simulate::systems::{vfx_budget_account, vfx_budget_begin_frame};

fn begin_budget(world: &mut World) {
    let mut system = vfx_budget_begin_frame.into_system();
    system.initialize(world);
    system.run(world);
    account_budget::<TestCpuSystem>(world);
    account_budget::<TestGpuSystem>(world);
    {
        account_budget::<TestCpuSystem2D>(world);
        account_budget::<TestGpuSystem2D>(world);
    }
}

fn account_budget<C: ParticleSystemComponent>(world: &mut World) {
    let mut system = vfx_budget_account::<C>.into_system();
    system.initialize(world);
    system.run(world);
}

fn register_budget_components(world: &mut World) {
    world.register_component::<TestGpuSystem>("TestGpuSystem");
    {
        world.register_component::<TestCpuSystem2D>("TestCpuSystem2D");
        world.register_component::<TestGpuSystem2D>("TestGpuSystem2D");
    }
}

#[test]
fn every_backend_and_dimension_counts_without_a_transform() {
    let effect = point_effect(0.0, 100.0);
    let mut world = world_fixture(AssetId::new(), &effect);
    register_budget_components(&mut world);
    let mut cpu_3d = TestCpuSystem::default();
    cpu_3d.emit(2);
    cpu_3d
        .simulate_step(&effect, DT, Vector3::ZERO, Quaternion::IDENTITY)
        .unwrap();
    let mut cpu_2d = TestCpuSystem2D::default();
    cpu_2d.emit(3);
    cpu_2d.simulate_step(&effect, DT, Vector2::ZERO, 0.0).unwrap();
    let mut gpu_3d = TestGpuSystem::default();
    gpu_3d.emit(4);
    gpu_3d
        .simulate_step(&effect, DT, Vector3::ZERO, Quaternion::IDENTITY)
        .unwrap();
    let mut gpu_2d = TestGpuSystem2D::default();
    gpu_2d.emit(5);
    gpu_2d.simulate_step(&effect, DT, Vector2::ZERO, 0.0).unwrap();
    let entity = world.spawn();
    world.add_component(entity, cpu_3d);
    world.add_component(entity, cpu_2d);
    world.add_component(entity, gpu_3d);
    world.add_component(entity, gpu_2d);
    world.insert_resource(VfxBudget::with_global_budget(15));
    begin_budget(&mut world);
    assert_eq!(world.get_resource::<VfxBudget>().unwrap().frame_remaining(), 1);
}

#[test]
fn repeated_gpu_frames_cannot_spend_unreported_admissions() {
    for readback_delay in [None, Some(4)] {
        let id = AssetId::new();
        let effect = point_effect(400.0, 100.0);
        let mut world = world_fixture(id, &effect);
        register_budget_components(&mut world);
        world.insert_resource(VfxBudget::with_global_budget(100));
        let entity = world.spawn();
        world.add_component(entity, TestGpuSystem::from_ref(AssetRef::new(id)));
        world.add_component(entity, fixture_transform(Vector3::ZERO));
        let mut actual = 0;
        for frame in 1..=12 {
            begin_budget(&mut world);
            let mut system = simulate_fixture::<TestGpuSystem>.into_system();
            system.initialize(&mut world);
            system.run(&mut world);
            let mut emitter = world.get_component_mut::<TestGpuSystem>(entity).unwrap();
            let plan = emitter.take_gpu_plan();
            actual += plan.steps.iter().map(|step| step.spawn).sum::<u32>();
            assert_eq!(actual, 100, "frame {frame}, delay {readback_delay:?}");
            assert_eq!(emitter.core().budget_count(), 100);
            if readback_delay == Some(frame) {
                let clear_generation = emitter.clear_generation();
                emitter.record_gpu_sample(crate::gpu::AliveSample {
                    clear_generation,
                    frame: 1,
                    alive: 100,
                    children: 0,
                });
            }
        }
    }
}

#[test]
fn children_and_retained_inactive_particles_share_the_budget() {
    let id = AssetId::new();
    let child_id = AssetId::new();
    let mut parent = point_effect(0.0, 100.0);
    parent.emission.bursts = vec![Burst::once(0.0, 2)];
    parent.sub_emitters = vec![SubEmitterDesc::new(
        SubEmitterEventDesc::Birth,
        AssetRef::new(child_id),
        10,
    )];
    let child = point_effect(0.0, 100.0);
    let mut world = world_fixture(child_id, &child);
    register_budget_components(&mut world);
    world.resource_mut::<AssetServer>().add_catalog(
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
    let handle = world
        .get_resource::<AssetServer>()
        .unwrap()
        .load_from_bytes::<ParticleEffect>(id, &encode_binary_value(&value).unwrap());
    world.resource_mut::<AssetServer>().process_dependencies();
    assert_eq!(
        handle.state(),
        AssetState::Loaded,
        "{:?}",
        acacia_loader::engine::handle_error(&handle)
    );
    world.insert_resource(VfxBudget::with_global_budget(7));
    let first = spawn_fixture(&mut world, id, Vector3::ZERO);
    begin_budget(&mut world);
    run_simulate_fixture(&mut world);
    assert_eq!(fixture_emitter(&world, first).particle_count(), 2);
    assert_eq!(fixture_emitter(&world, first).sub_emitter_particle_count(), 5);

    world.set_component_enabled::<TestCpuSystem>(first, false);
    world.remove_component::<WorldTransform3D>(first);
    let second = spawn_fixture(&mut world, id, Vector3::ZERO);
    for _ in 0..3 {
        begin_budget(&mut world);
        assert_eq!(world.get_resource::<VfxBudget>().unwrap().frame_remaining(), 0);
        run_simulate_fixture(&mut world);
        assert_eq!(fixture_emitter(&world, second).particle_count(), 0);
        assert_eq!(fixture_emitter(&world, first).core().budget_count(), 7);
    }
}

#[test]
fn gpu_children_reserve_the_same_headroom_as_their_parent() {
    let mut parent = point_effect(0.0, 100.0);
    parent.emission.bursts = vec![Burst::once(0.0, 2)];
    parent.sub_emitters = vec![SubEmitterDesc::new(
        SubEmitterEventDesc::Birth,
        AssetRef::new(AssetId::new()),
        10,
    )];
    let effect = CompiledEffect::compile(&parent);
    let child = Arc::new(CompiledEffect::compile(&point_effect(0.0, 100.0)));
    let mut emitter = TestGpuSystem::default();
    let mut budget = VfxBudget::with_global_budget(7);
    let mut inputs = StepInputs::standalone(EmitterTransform::default(), 1, 1000);
    inputs.budget = Some(&mut budget);
    emitter.simulate_compiled(&effect, DT, inputs);
    emitter.simulate_sub_emitters(&effect, &[Some(child)], DT, Some(&mut budget));
    let plan = emitter.take_gpu_plan();
    assert_eq!(plan.children[0].spawn, 5);
    assert_eq!(emitter.core().budget_count(), 7);
    budget.begin_frame();
    budget.account(emitter.core().budget_count());
    assert_eq!(budget.frame_remaining(), 0);
}

#[test]
fn fixed_steps_obey_the_budget_on_both_backends() {
    let mut effect = point_effect(1000.0, 100.0);
    effect.lifecycle.prewarm = true;
    effect.lifecycle.duration = Some(1.0);
    let effect = CompiledEffect::compile(&effect);
    let check = |seek: bool| {
        let mut cpu = TestCpuSystem::default();
        let mut gpu = TestGpuSystem::default();
        if seek {
            cpu.simulate(1.0, false).unwrap();
            gpu.simulate(1.0, false).unwrap();
        }
        let mut budget = VfxBudget::with_global_budget(7);
        let mut inputs = StepInputs::standalone(EmitterTransform::default(), 1, 1000);
        inputs.budget = Some(&mut budget);
        cpu.simulate_compiled(&effect, DT, inputs);
        assert_eq!(cpu.particle_count(), 7);
        budget.begin_frame();
        let mut inputs = StepInputs::standalone(EmitterTransform::default(), 1, 1000);
        inputs.budget = Some(&mut budget);
        gpu.simulate_compiled(&effect, DT, inputs);
        assert_eq!(gpu.core().budget_count(), 7);
    };
    check(false);
    check(true);
}
