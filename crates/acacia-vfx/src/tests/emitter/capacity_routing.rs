use super::*;

fn effect_with_cap(max_particles: u32) -> ParticleEffect {
    let mut effect = crate::test_support::rate_effect(0.0, 100.0);
    effect.lifecycle.max_particles = max_particles;
    effect
}

#[test]
fn default_emitter_takes_its_cap_from_the_effect() {
    let emitter = ParticleSystem3D::default();
    assert_eq!(emitter.max_particles, 0, "0 means: use the effect's cap");
    assert_eq!(emitter.effective_capacity(&effect_with_cap(48)), 48);
}

#[test]
fn a_non_zero_component_cap_overrides_the_effect() {
    let mut emitter = ParticleSystem3D {
        max_particles: 12,
        ..Default::default()
    };
    assert_eq!(emitter.effective_capacity(&effect_with_cap(48)), 12);
    // Overriding upward is allowed too: the component is the instance's say.
    emitter.max_particles = 96;
    assert_eq!(emitter.effective_capacity(&effect_with_cap(48)), 96);
}

#[test]
fn cpu_simulation_caps_a_zero_cap_emitter_at_the_effects_cap() {
    let effect = effect_with_cap(5);
    let mut emitter = ParticleSystem3D::default();
    emitter.emit(20);
    emitter.simulate_step(&effect, 0.016, Vec3::ZERO, Quat::IDENTITY);
    assert_eq!(emitter.particle_count(), 5);
    assert_eq!(emitter.particles().capacity(), 5);
}

#[test]
fn a_node_file_without_max_particles_deserializes_to_the_effect_cap() {
    // Older node files omit the field: it must not mean "zero particles".
    let mut authored = ParticleSystem3D::from_ref(AssetRef::new(AssetId::new()));
    authored.max_particles = 7;
    let mut document = serde_json::to_value(&authored).expect("serialize");
    document
        .as_object_mut()
        .expect("emitter serializes as a table")
        .remove("max_particles");
    let emitter: ParticleSystem3D = serde_json::from_value(document).expect("deserialize");
    assert_eq!(emitter.max_particles, 0);
    assert_eq!(emitter.effective_capacity(&effect_with_cap(300)), 300);
}

#[test]
fn routing_to_the_cpu_keeps_the_authored_backend() {
    let mut emitter = ParticleSystem3D {
        backend: ParticleBackend::Gpu,
        ..Default::default()
    };
    assert_eq!(emitter.effective_backend(), ParticleBackend::Gpu);

    assert!(emitter.route_to_cpu(), "first route reports the change");
    assert!(!emitter.route_to_cpu(), "later routes are silent");
    assert_eq!(
        emitter.backend,
        ParticleBackend::Gpu,
        "authored field untouched"
    );
    assert_eq!(emitter.effective_backend(), ParticleBackend::Cpu);

    // The CPU simulate path now runs it.
    emitter.emit(3);
    emitter.simulate_step(&effect_with_cap(16), 0.016, Vec3::ZERO, Quat::IDENTITY);
    assert_eq!(emitter.particle_count(), 3);
    // And the GPU spawn step no longer does.
    let compiled = CompiledEffect::compile(&effect_with_cap(16));
    let transform = EmitterTransform::new(Vec3::ZERO, Quat::IDENTITY);
    assert!(emitter
        .gpu_spawn_step(&compiled, 0.016, transform, None, true, None)
        .is_none());
}

#[test]
fn a_routed_emitter_serializes_its_authored_backend() {
    let mut emitter = ParticleSystem3D {
        backend: ParticleBackend::Gpu,
        ..Default::default()
    };
    emitter.route_to_cpu();
    let json = serde_json::to_string(&emitter).expect("serialize");
    let parsed: ParticleSystem3D = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(parsed.backend, ParticleBackend::Gpu);
    assert_eq!(parsed.effective_backend(), ParticleBackend::Gpu);
}

#[test]
fn every_clear_moves_the_clear_generation_on() {
    let mut emitter = ParticleSystem3D::default();
    let start = emitter.clear_generation();
    emitter.clear();
    assert_eq!(emitter.clear_generation(), start.wrapping_add(1));
    emitter.stop_with(StopBehavior::StopEmittingAndClear);
    assert_eq!(emitter.clear_generation(), start.wrapping_add(2));
    emitter.restart(false);
    assert_eq!(emitter.clear_generation(), start.wrapping_add(3));
    // Pausing and playing keep the particles, so the generation holds.
    emitter.pause();
    emitter.play();
    assert_eq!(emitter.clear_generation(), start.wrapping_add(3));
}
