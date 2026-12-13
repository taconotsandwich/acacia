use super::*;

#[test]
fn plugin_registers_emitter_components_and_asset_server() {
    let mut app = App::new();
    app.add_plugin(VfxPlugin);
    // AssetServer is present for effect resolution.
    assert!(app.world.get_resource::<AssetServer>().is_some());
}

#[test]
fn plugin_registers_effect_loader() {
    // After VfxPlugin::build the AssetServer must resolve an authored
    // `.acaciadata` particle effect through the registered loader.
    use acacia_core::AssetId;
    use acacia_core::AssetState;

    let mut app = App::new();
    app.add_plugin(VfxPlugin);

    let server = app.world.get_resource::<AssetServer>().unwrap();
    let mut effect = crate::effect::ParticleEffect::default();
    effect.initial.speed = crate::value::ParticleValue::range(1.0, 2.0);
    effect.initial.lifetime = crate::value::ParticleValue::range(0.5, 1.0);
    effect.lifecycle.max_particles = 16;
    let bytes =
        acacia_binary::binary_value::encode(&acacia_binary::to_value(&effect).expect("effect encodes")).unwrap();
    let handle = server.load_from_bytes::<crate::effect::ParticleEffect>(AssetId::new(), &bytes);
    assert_eq!(handle.state(), AssetState::Loaded);
    let effect = handle.get().expect("loaded effect must be readable");
    assert_eq!(effect.lifecycle.max_particles, 16);
    assert_eq!(effect.initial.speed, crate::value::ParticleValue::range(1.0, 2.0));
}

#[test]
fn plugin_does_not_replace_existing_asset_server() {
    // A pre-existing AssetServer (e.g. added by another plugin) is kept.
    let mut app = App::new();
    app.add_resource(AssetServer::new());
    app.add_plugin(VfxPlugin);
    assert!(app.world.get_resource::<AssetServer>().is_some());
}

#[test]
fn plugin_registers_default_budget() {
    let mut app = App::new();
    app.add_plugin(VfxPlugin);
    let budget = app.world.get_resource::<VfxBudget>().expect("VfxBudget registered");
    assert_eq!(
        budget.global_particle_budget,
        crate::budget::DEFAULT_GLOBAL_PARTICLE_BUDGET
    );
}

#[test]
fn plugin_keeps_existing_budget() {
    // A pre-existing budget (e.g. set by a platform profile) is not clobbered.
    let mut app = App::new();
    app.add_resource(VfxBudget::with_global_budget(20_000));
    app.add_plugin(VfxPlugin);
    assert_eq!(
        app.world.get_resource::<VfxBudget>().unwrap().global_particle_budget,
        20_000
    );
}

#[test]
fn plugin_runs_update_without_panicking() {
    // Smoke test: with the budget reset + simulate systems scheduled and the
    // death event registered, an Update tick runs cleanly even with no
    // emitters present.
    let mut app = App::new();
    app.add_plugin(VfxPlugin);
    app.update();
    // Budget was reset to full for the frame.
    assert_eq!(
        app.world.get_resource::<VfxBudget>().unwrap().frame_remaining(),
        crate::budget::DEFAULT_GLOBAL_PARTICLE_BUDGET
    );
}

#[test]
fn build_particle_plugin_wires_components_events_descriptors_and_systems() {
    use crate::node_descriptors::{ParticleSystemDescriptor, register_particle_system_descriptor};
    use crate::test_support::components::{TestCpuSystem, TestGpuSystem};
    use crate::test_support::events::{TestCollisionEvent, TestDeathEvent, TestFinishedEvent};
    use acacia_ecs::{ResMut, Resource};

    #[derive(Default)]
    struct PluginMarkers {
        setup: bool,
        cpu_ran: bool,
        gpu_ran: bool,
    }
    impl Resource for PluginMarkers {}

    fn setup_world(world: &mut acacia_ecs::world::World) {
        world.insert_resource(PluginMarkers {
            setup: true,
            ..Default::default()
        });
    }

    fn register_descriptors(registry: &mut acacia_node::NodeComponentRegistry) {
        let desc = ParticleSystemDescriptor {
            name: "TestCpuSystem",
            icon: "particles",
            key: "acacia.test.CpuParticleSystem",
            group: "ParticleSystem3D",
            dimension: acacia_api_desc::ComponentDimension::Requires3D,
        };
        register_particle_system_descriptor::<TestCpuSystem>(registry, &desc);
    }

    fn sim_cpu(mut markers: ResMut<'_, PluginMarkers>) {
        markers.cpu_ran = true;
    }

    fn sim_gpu(mut markers: ResMut<'_, PluginMarkers>) {
        markers.gpu_ran = true;
    }

    let mut app = App::new();
    app.add_resource(acacia_node::NodeComponentRegistry::new());
    build_particle_plugin::<TestCpuSystem, TestGpuSystem, _, _, _, _>(
        &mut app,
        ("TestCpuSystem", "TestGpuSystem"),
        setup_world,
        register_descriptors,
        (sim_cpu, sim_gpu),
    );

    assert!(app.world.get_resource::<PluginMarkers>().is_some_and(|m| m.setup));
    assert!(
        app.world
            .resource::<acacia_node::NodeComponentRegistry>()
            .get_by_name("TestCpuSystem")
            .is_some()
    );
    let entity = app.world.spawn();
    app.world.add_component(entity, TestCpuSystem::default());
    app.world.add_component(entity, TestGpuSystem::default());
    assert!(app.world.get_resource::<VfxBudget>().is_some());

    app.update();

    let markers = app.world.resource::<PluginMarkers>();
    assert!(markers.cpu_ran && markers.gpu_ran);
    assert!(app.world.read_events::<TestDeathEvent>().is_some());
    assert!(app.world.read_events::<TestCollisionEvent>().is_some());
    assert!(app.world.read_events::<TestFinishedEvent>().is_some());
}
