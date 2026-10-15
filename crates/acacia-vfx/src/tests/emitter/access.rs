//! Emit overrides, instance parameters and per-particle read/write.

use super::*;
use acacia_core::AssetId;

use crate::effect::SimulationSpace;
use crate::parameters::{ParameterDecl, ParameterKind};
use crate::test_support::{rate_effect, step_env, Env};
use crate::value::ParticleValue;

fn emitter() -> CpuParticleSystem3D {
    CpuParticleSystem3D::from_ref(AssetRef::new(AssetId::new()))
}

fn step_at(emitter: &mut CpuParticleSystem3D, effect: &ParticleEffect, dt: f32, at: Vec3) {
    step_env(emitter, effect, dt, Env::at(at));
}

fn read(emitter: &CpuParticleSystem3D) -> Vec<Particle3D> {
    let mut particles = Vec::new();
    emitter.read_particles(&mut particles);
    particles
}

#[test]
fn emit_with_overrides_the_spawned_values() {
    let effect = rate_effect(0.0, 1.0);
    let mut emitter = emitter();
    let red = Vec4::new(1.0, 0.0, 0.0, 1.0);
    emitter.emit_with(
        2,
        EmitParams3D::new()
            .with_position(Vec3::new(1.0, 2.0, 3.0))
            .with_velocity(Vec3::X)
            .with_lifetime(0.75)
            .with_size(2.0)
            .with_color(red),
    );
    assert_eq!(emitter.pending_emit(), 2);
    step_at(&mut emitter, &effect, 0.25, Vec3::ZERO);
    let particles = read(&emitter);
    assert_eq!(particles.len(), 2);
    for particle in &particles {
        assert!((particle.position - Vec3::new(1.25, 2.0, 3.0)).length() < 1e-5);
        assert_eq!(particle.velocity, Vec3::X);
        assert_eq!(particle.lifetime, 0.75);
        assert_eq!(particle.size, 2.0);
        assert_eq!(particle.color, red);
    }
    assert_eq!(emitter.pending_emit(), 0);
}

#[test]
fn emit_with_takes_world_positions_in_a_local_space_effect() {
    let mut effect = rate_effect(0.0, 1.0);
    effect.lifecycle.simulation_space = SimulationSpace::Local;
    let mut emitter = emitter();
    let at = Vec3::new(10.0, 0.0, 0.0);
    // The first step records the emitter transform.
    step_at(&mut emitter, &effect, 0.25, at);
    emitter.emit_with(
        1,
        EmitParams3D::new().with_position(Vec3::new(11.0, 0.0, 0.0)),
    );
    step_at(&mut emitter, &effect, 0.25, at);
    let particles = read(&emitter);
    assert_eq!(particles.len(), 1);
    assert!((particles[0].position - Vec3::new(11.0, 0.0, 0.0)).length() < 1e-5);
    assert!(
        (emitter.particles().positions()[0] - Vec3::X).length() < 1e-5,
        "stored in the emitter's frame"
    );
}

#[test]
fn emit_with_a_shape_offset_adds_the_shape_sample() {
    let mut effect = rate_effect(0.0, 1.0);
    effect.shape = crate::effect::EmitterShapeDesc::Sphere { radius: 1.0 };
    let mut emitter = emitter();
    emitter.emit_with(
        8,
        EmitParams3D::new()
            .with_position(Vec3::new(5.0, 0.0, 0.0))
            .with_velocity(Vec3::ZERO)
            .with_shape_offset(),
    );
    step_at(&mut emitter, &effect, 0.25, Vec3::ZERO);
    for particle in read(&emitter) {
        let offset = particle.position - Vec3::new(5.0, 0.0, 0.0);
        assert!(offset.length() <= 1.0 + 1e-4, "{offset:?}");
    }
}

fn scaled_effect() -> ParticleEffect {
    let mut effect = rate_effect(4.0, 1.0);
    effect
        .parameters
        .push(ParameterDecl::new("scale", ParameterValue::Float(1.0)));
    effect.initial.size = ParticleValue::binding("scale");
    effect
}

#[test]
fn a_stopped_system_reads_its_effect_parameters() {
    let effect = scaled_effect();
    let mut emitter =
        CpuParticleSystem3D::from_authored(AssetRef::new(AssetId::new()), 0, 0, false);
    assert!(!emitter.has_parameter("scale"), "not loaded yet");
    assert_eq!(emitter.parameter("scale"), None);
    step_at(&mut emitter, &effect, 0.25, Vec3::ZERO);
    assert!(emitter.is_stopped(), "never played");
    assert!(emitter.has_parameter("scale"));
    assert_eq!(emitter.parameter("scale"), Some(ParameterValue::Float(1.0)));
    assert_eq!(emitter.parameter("missing"), None);
}

#[test]
fn a_paused_system_takes_on_a_swapped_effect() {
    let mut tinted = rate_effect(4.0, 1.0);
    tinted.lifecycle.simulation_space = SimulationSpace::Local;
    tinted
        .parameters
        .push(ParameterDecl::new("tint", ParameterValue::Color(Vec4::ONE)));
    let mut emitter = emitter();
    step_at(&mut emitter, &scaled_effect(), 0.25, Vec3::ZERO);
    assert_eq!(emitter.particle_count(), 1);
    emitter.pause();

    step_at(&mut emitter, &tinted, 0.25, Vec3::ZERO);
    assert!(emitter.is_paused());
    assert!(!emitter.has_parameter("scale"));
    assert_eq!(
        emitter.parameter("tint"),
        Some(ParameterValue::Color(Vec4::ONE))
    );
    assert_eq!(
        emitter.particle_count(),
        0,
        "the world-space particles do not carry over into local space"
    );
}

#[test]
fn a_parameter_override_drives_the_bound_value() {
    let effect = scaled_effect();
    let mut emitter = emitter();
    emitter.set_parameter("scale", ParameterValue::Float(3.0));
    step_at(&mut emitter, &effect, 0.25, Vec3::ZERO);
    assert_eq!(emitter.parameter("scale"), Some(ParameterValue::Float(3.0)));
    assert!(read(&emitter).iter().all(|particle| particle.size == 3.0));

    // A mistyped override is ignored: the default applies.
    emitter.set_parameter("scale", ParameterValue::Int(5));
    assert_eq!(emitter.parameter("scale"), Some(ParameterValue::Float(1.0)));

    assert!(emitter.reset_parameter("scale"));
    assert!(!emitter.reset_parameter("scale"));
    assert!(emitter.parameters.is_empty());
}

#[test]
fn parameter_overrides_round_trip_through_serde() {
    let mut emitter = emitter();
    emitter.set_parameter("scale", ParameterValue::Float(2.5));
    emitter.set_parameter("tint", ParameterValue::Color(Vec4::new(1.0, 0.5, 0.0, 1.0)));
    emitter.set_parameter("on", ParameterValue::Bool(true));
    emitter.set_parameter("count", ParameterValue::Int(-3));
    let value = acacia_binary::to_value(&emitter).expect("serializes");
    let back: CpuParticleSystem3D = acacia_binary::from_value(value).expect("deserializes");
    assert_eq!(back.parameters, emitter.parameters);
    let kinds: Vec<ParameterKind> = back
        .parameters
        .iter()
        .map(|(_, value)| value.kind())
        .collect();
    assert_eq!(
        kinds,
        [
            ParameterKind::Float,
            ParameterKind::Color,
            ParameterKind::Bool,
            ParameterKind::Int
        ]
    );
}

#[test]
fn an_emitter_without_overrides_omits_them_on_disk() {
    let value = acacia_binary::to_value(emitter()).expect("serializes");
    let text = format!("{value:?}");
    assert!(!text.contains("parameters"), "{text}");
}

#[test]
fn written_particles_read_back_in_world_space() {
    let mut effect = rate_effect(0.0, 10.0);
    effect.lifecycle.simulation_space = SimulationSpace::Local;
    let mut emitter = emitter();
    let at = Vec3::new(0.0, 5.0, 0.0);
    step_at(&mut emitter, &effect, 0.25, at);

    let mut particle = Particle3D::new(Vec3::new(1.0, 5.0, 0.0), Vec3::Y, 2.0);
    particle.age = 0.5;
    particle.size = 4.0;
    particle.color = Vec4::new(0.0, 1.0, 0.0, 1.0);
    assert_eq!(emitter.write_particles(&[particle, particle]), 2);
    assert_eq!(emitter.particle_count(), 2);
    assert_eq!(read(&emitter), vec![particle, particle]);
    assert!(
        (emitter.particles().positions()[0] - Vec3::X).length() < 1e-5,
        "stored in the emitter's frame"
    );
}

#[test]
fn rewriting_particles_keeps_the_survivors_seeds() {
    let effect = rate_effect(8.0, 10.0);
    let mut emitter = emitter();
    step_at(&mut emitter, &effect, 0.5, Vec3::ZERO);
    let seeds = emitter.particles().seeds().to_vec();
    assert_eq!(seeds.len(), 4);
    let mut particles = read(&emitter);
    particles.push(Particle3D::new(Vec3::ZERO, Vec3::ZERO, 1.0));
    assert_eq!(emitter.write_particles(&particles), 5);
    let after = emitter.particles().seeds();
    assert_eq!(&after[..4], &seeds[..]);
    assert!(!seeds.contains(&after[4]), "a new slot gets a fresh seed");

    particles.truncate(2);
    emitter.write_particles(&particles);
    assert_eq!(emitter.particles().seeds(), &seeds[..2]);
}
