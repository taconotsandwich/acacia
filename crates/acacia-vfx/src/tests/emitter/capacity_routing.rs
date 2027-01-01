use super::*;
use crate::emitter::control::ParticleStopBehavior;
use crate::emitter::runtime::ParticleSystemExt;

fn effect_with_cap(max_particles: u32) -> ParticleEffect {
    let mut effect = crate::test_support::rate_effect(0.0, 100.0);
    effect.lifecycle.max_particles = max_particles;
    effect
}

/// The cap `emitter` runs `effect` with.
fn cap(emitter: &TestCpuSystem, effect: &ParticleEffect) -> u32 {
    emitter.capacity_for(effect.lifecycle.max_particles)
}

#[test]
fn default_emitter_takes_its_cap_from_the_effect() {
    let emitter = TestCpuSystem::default();
    assert_eq!(emitter.max_particles(), 0, "0 means: use the effect's cap");
    assert_eq!(cap(&emitter, &effect_with_cap(48)), 48);
}

#[test]
fn a_non_zero_component_cap_overrides_the_effect() {
    let mut emitter = TestCpuSystem::default();
    emitter.set_max_particles(12);
    assert_eq!(cap(&emitter, &effect_with_cap(48)), 12);
    // Overriding upward is allowed too: the component is the instance's say.
    emitter.set_max_particles(96);
    assert_eq!(cap(&emitter, &effect_with_cap(48)), 96);
}

#[test]
fn cpu_simulation_caps_a_zero_cap_emitter_at_the_effects_cap() {
    let effect = effect_with_cap(5);
    let mut emitter = TestCpuSystem::default();
    emitter.emit(20);
    emitter
        .simulate_step(&effect, 0.016, Vector3::ZERO, Quaternion::IDENTITY)
        .unwrap();
    assert_eq!(emitter.particle_count(), 5);
    assert_eq!(emitter.particle_buffer().capacity(), 5);
}

#[test]
fn a_node_file_without_max_particles_deserializes_to_the_effect_cap() {
    // Older node files omit the field: it must not mean "zero particles".
    let mut authored = TestCpuSystem::from_ref(AssetRef::new(AssetId::new()));
    authored.set_max_particles(7);
    let mut document = serde_json::to_value(&authored).expect("serialize");
    document
        .as_object_mut()
        .expect("emitter serializes as a table")
        .remove("max_particles");
    let emitter: TestCpuSystem = serde_json::from_value(document).expect("deserialize");
    assert_eq!(emitter.max_particles(), 0);
    assert_eq!(cap(&emitter, &effect_with_cap(300)), 300);
}

#[test]
fn every_clear_moves_the_clear_generation_on() {
    let mut emitter = TestGpuSystem::default();
    let start = emitter.clear_generation();
    emitter.clear();
    assert_eq!(emitter.clear_generation(), start.wrapping_add(1));
    emitter.stop_with(ParticleStopBehavior::StopEmittingAndClear);
    assert_eq!(emitter.clear_generation(), start.wrapping_add(2));
    // A restart clears, then plays from a fresh spawn count.
    emitter.restart(false);
    let restarted = emitter.clear_generation();
    assert_ne!(restarted, start.wrapping_add(2));
    // Pausing and playing keep the particles, so the generation holds.
    emitter.pause();
    emitter.play();
    assert_eq!(emitter.clear_generation(), restarted);
}

/// An effect spawning 40 particles a second that live for 100 seconds.
fn filling_effect(max_particles: u32) -> ParticleEffect {
    let mut effect = crate::test_support::rate_effect(40.0, 100.0);
    effect.lifecycle.max_particles = max_particles;
    effect
}

#[test]
fn a_write_keeps_the_first_capped_particles() {
    let effect = effect_with_cap(10);
    let mut emitter = TestCpuSystem::default();
    let particles: Vec<TestParticle> = (0..100)
        .map(|i| TestParticle::new(Vector3::new(i as f32, 0.0, 0.0), Vector3::ZERO, 50.0))
        .collect();
    assert_eq!(
        emitter.set_particles(&particles).unwrap(),
        0,
        "nothing is kept before the effect is known"
    );
    emitter
        .simulate_step(&effect, 0.016, Vector3::ZERO, Quaternion::IDENTITY)
        .unwrap();
    assert_eq!(emitter.set_particles(&particles).unwrap(), 10, "the effect's cap");
    let mut kept = Vec::new();
    emitter.particles_into(&mut kept);
    let xs: Vec<f32> = kept.iter().map(|particle| particle.position.x).collect();
    assert_eq!(xs, (0..10).map(|i| i as f32).collect::<Vec<_>>());

    emitter.set_max_particles(3);
    assert_eq!(
        emitter.set_particles(&particles).unwrap(),
        3,
        "the system's own cap wins"
    );
}

#[test]
fn raising_the_cap_while_full_keeps_every_particle() {
    let effect = filling_effect(5);
    let mut emitter = TestCpuSystem::default();
    emitter
        .simulate_step(&effect, 0.25, Vector3::ZERO, Quaternion::IDENTITY)
        .unwrap();
    assert_eq!(emitter.particle_count(), 5, "10 asked for, 5 fit");
    let seeds = emitter.particle_buffer().seeds().to_vec();

    emitter.set_max_particles(20);
    emitter
        .simulate_step(&effect, 0.25, Vector3::ZERO, Quaternion::IDENTITY)
        .unwrap();
    assert_eq!(emitter.particle_count(), 15);
    assert_eq!(&emitter.particle_buffer().seeds()[..5], &seeds[..]);
}

#[test]
fn lowering_the_cap_drains_without_killing() {
    let effect = filling_effect(20);
    let mut emitter = TestCpuSystem::default();
    emitter
        .simulate_step(&effect, 0.5, Vector3::ZERO, Quaternion::IDENTITY)
        .unwrap();
    assert_eq!(emitter.particle_count(), 20);

    emitter.set_max_particles(5);
    emitter
        .simulate_step(&effect, 0.5, Vector3::ZERO, Quaternion::IDENTITY)
        .unwrap();
    assert_eq!(
        emitter.particle_count(),
        20,
        "none is killed and none spawns above the cap"
    );
}
