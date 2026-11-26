use super::*;

#[test]
fn plugin_registers_emitter_components_and_asset_server() {
    let mut app = App::new();
    app.add_plugin(VfxPlugin);
    // AssetServer is present for effect resolution.
    assert!(app.world.get_resource::<AssetServer>().is_some());
    // Components are registered (spawning + adding them does not panic).
    let e = app.world.spawn();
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
