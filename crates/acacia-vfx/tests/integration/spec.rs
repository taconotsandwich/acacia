use acacia_vfx::{
    validate_effect_for, CollisionMode, ParticleBackend, ParticleDimension, ParticleEffect,
    ValidationTarget, CAPABILITIES,
};

#[test]
fn the_capability_table_matches_the_validator() {
    let mut world_collision = ParticleEffect::default();
    world_collision.collision.mode = CollisionMode::World;
    let mut depth_collision = ParticleEffect::default();
    depth_collision.collision.mode = CollisionMode::Depth;
    let mut death_events = ParticleEffect::default();
    death_events.events.death = true;
    let mut collision_events = ParticleEffect::default();
    collision_events.events.collision = true;
    let mut covered = std::collections::BTreeSet::new();

    for effect in [
        world_collision,
        depth_collision,
        death_events,
        collision_events,
    ] {
        let capabilities: Vec<_> = CAPABILITIES
            .iter()
            .filter(|capability| capability.is_used_by(&effect))
            .collect();
        assert_eq!(capabilities.len(), 1, "each effect isolates one capability");
        let capability = capabilities[0];
        assert!(covered.insert(capability.feature));
        for backend in [ParticleBackend::Cpu, ParticleBackend::Gpu] {
            for dimension in [ParticleDimension::D2, ParticleDimension::D3] {
                let target = ValidationTarget::new(backend, dimension);
                let report = validate_effect_for(&effect, target);
                assert_eq!(
                    !report.has_errors(),
                    capability.runs_for(target),
                    "{} on {target:?}: {report:?}",
                    capability.feature
                );
                for error in report.errors() {
                    assert_eq!(error.path, capability.path);
                }
            }
        }
    }
    assert_eq!(covered.len(), CAPABILITIES.len());
}
