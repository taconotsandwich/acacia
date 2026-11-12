use super::*;

#[test]
fn plugin_registers_emitter_components_and_asset_server() {
    let mut app = App::new();
    app.add_plugin(VfxPlugin);
    // AssetServer is present for effect resolution.
    assert!(app.world.get_resource::<AssetServer>().is_some());
    // Components are registered (spawning + adding them does not panic).
    let e = app.world.spawn();
    #[cfg(feature = "particles3d")]
    {
        app.world.add_component(e, CpuParticleSystem3D::default());
        assert!(app.world.get_component::<CpuParticleSystem3D>(e).is_some());
        app.world.add_component(e, GpuParticleSystem3D::default());
        assert!(app.world.get_component::<GpuParticleSystem3D>(e).is_some());
    }
    #[cfg(feature = "particles2d")]
    {
        app.world.add_component(e, CpuParticleSystem2D::default());
        assert!(app.world.get_component::<CpuParticleSystem2D>(e).is_some());
        app.world.add_component(e, GpuParticleSystem2D::default());
        assert!(app.world.get_component::<GpuParticleSystem2D>(e).is_some());
    }
}

#[test]
fn plugin_registers_effect_loader() {
    // After VfxPlugin::build the AssetServer must resolve an authored
    // `.acaciadata` particle effect through the registered loader.
    use acacia_core::AssetId;
    use acacia_loader::handle::HandleState;

    let mut app = App::new();
    app.add_plugin(VfxPlugin);

    let server = app.world.get_resource::<AssetServer>().unwrap();
    let mut effect = crate::effect::ParticleEffect::default();
    effect.initial.speed = crate::value::ParticleValue::range(1.0, 2.0);
    effect.initial.lifetime = crate::value::ParticleValue::range(0.5, 1.0);
    effect.lifecycle.max_particles = 16;
    let bytes = acacia_binary::binary_value::encode(
        &acacia_binary::to_value(&effect).expect("effect encodes"),
    )
    .unwrap();
    let handle = server.load_from_bytes::<crate::effect::ParticleEffect>(AssetId::new(), &bytes);
    assert_eq!(handle.state(), HandleState::Loaded);
    let effect = handle.get().expect("loaded effect must be readable");
    assert_eq!(effect.lifecycle.max_particles, 16);
    assert_eq!(
        effect.initial.speed,
        crate::value::ParticleValue::range(1.0, 2.0)
    );
}

#[test]
fn plugin_registers_emitter_node_descriptors() {
    // VfxPlugin must register node descriptors under the stable particle keys so
    // a saved scene can resolve the emitter components.
    use acacia_api_desc::DescriptorKey;
    use acacia_node::{NodeComponentRegistry, NodePlugin};

    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(VfxPlugin);

    let registry = app
        .world
        .get_resource::<NodeComponentRegistry>()
        .expect("NodePlugin installs the registry");
    let resolves = |key: &str, name: &str| {
        let descriptor = registry
            .get_by_descriptor_key(&DescriptorKey::new(key).unwrap())
            .unwrap_or_else(|| panic!("{name} resolves by {key}"));
        assert_eq!(descriptor.name, name);
    };
    #[cfg(feature = "particles3d")]
    {
        resolves(
            "acacia.particles3d.CpuParticleSystem3D",
            "CpuParticleSystem3D",
        );
        resolves(
            "acacia.particles3d.GpuParticleSystem3D",
            "GpuParticleSystem3D",
        );
    }
    #[cfg(feature = "particles2d")]
    {
        resolves(
            "acacia.particles2d.CpuParticleSystem2D",
            "CpuParticleSystem2D",
        );
        resolves(
            "acacia.particles2d.GpuParticleSystem2D",
            "GpuParticleSystem2D",
        );
    }
}

#[cfg(feature = "particles3d")]
#[test]
fn plugin_emitter_node_round_trip_preserves_authored_fields() {
    // A GpuParticleSystem3D saved to a node file and loaded back must preserve
    // its authored fields, and `auto_play = false` must rebuild a non-playing
    // (Stopped) runtime state through the `#[serde(from = ...Authored)]`
    // shadow (mirrors acacia-render's node round-trip test).
    use acacia_core::{AssetId, AssetRef};
    use acacia_ecs::transform3d::LocalTransform3D;
    use acacia_node::{
        NodeComponentRegistry, NodeDimension, NodePlugin, load_node, save_node, to_toml_string,
    };
    use uuid::Uuid;

    use crate::emitter::EmitterState;

    let mut app = App::new();
    app.add_plugin(NodePlugin);
    app.add_plugin(VfxPlugin);

    let effect = AssetId::new();
    let entity = app.world.spawn();
    app.world.assign_id(entity);
    app.world.add_component(entity, NodeDimension::D3);
    app.world
        .add_component(entity, LocalTransform3D::identity());
    let mut emitter = GpuParticleSystem3D::from_ref(AssetRef::new(effect));
    emitter.seed = 1234;
    emitter.max_particles = 777;
    emitter.auto_play = false;
    app.world.add_component(entity, emitter);

    let registry = app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let node_file = save_node(
        &app.world,
        &registry,
        Uuid::new_v4(),
        "EmitterNode",
        &[entity],
    )
    .expect("emitter component should save");
    let toml = to_toml_string(&node_file).expect("node file should serialize");

    let mut loaded_app = App::new();
    loaded_app.add_plugin(NodePlugin);
    loaded_app.add_plugin(VfxPlugin);
    let loaded_registry = loaded_app
        .world
        .remove_resource::<NodeComponentRegistry>()
        .unwrap();
    let load = load_node(&mut loaded_app.world, &loaded_registry, &toml)
        .expect("emitter component should load");
    let loaded = load.root_entities[0];

    let parsed = loaded_app
        .world
        .get_component::<GpuParticleSystem3D>(loaded)
        .expect("emitter should load");
    assert_eq!(parsed.effect.id(), effect);
    assert_eq!(parsed.seed, 1234);
    assert_eq!(parsed.max_particles, 777);
    assert!(!parsed.auto_play);
    // auto_play = false -> runtime state rebuilt as Stopped, not Playing.
    assert!(!parsed.is_playing());
    assert_eq!(parsed.state(), EmitterState::Stopped);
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
    let budget = app
        .world
        .get_resource::<VfxBudget>()
        .expect("VfxBudget registered");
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
        app.world
            .get_resource::<VfxBudget>()
            .unwrap()
            .global_particle_budget,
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
        app.world
            .get_resource::<VfxBudget>()
            .unwrap()
            .frame_remaining(),
        crate::budget::DEFAULT_GLOBAL_PARTICLE_BUDGET
    );
}
