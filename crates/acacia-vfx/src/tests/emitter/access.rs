//! Emit overrides, instance parameters and per-particle read/write.

use super::*;
use crate::emitter::control::ParticleStopBehavior;
use crate::emitter::runtime::ParticleSystemExt;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, Color, Vector2};
use acacia_value::ValueShape;

use crate::effect::SimulationSpace;
use crate::error::ParticleSystemError;
use crate::parameters::{ParameterDecl, ParameterValue, ParticleParameter};
use crate::test_support::{Env, rate_effect, step_env};
use crate::value::ParticleValue;

fn emitter() -> TestCpuSystem {
    TestCpuSystem::from_ref(AssetRef::new(AssetId::new()))
}

fn step_at(emitter: &mut TestCpuSystem, effect: &ParticleEffect, dt: f32, at: Vector3) {
    step_env(emitter, effect, dt, Env::at(at));
}

fn read(emitter: &TestCpuSystem) -> Vec<TestParticle> {
    let mut particles = Vec::new();
    emitter.particles_into(&mut particles);
    particles
}

#[test]
fn particles_into_clears_the_list_and_returns_the_live_count() {
    let effect = rate_effect(0.0, 1.0);
    let mut emitter = emitter();
    emitter.emit(3);
    step_at(&mut emitter, &effect, 0.1, Vector3::ZERO);
    let live: Vec<TestParticle> = emitter.particles().collect();
    assert_eq!(live.len(), 3);

    let mut out = vec![live[0]; 5];
    assert_eq!(emitter.particles_into(&mut out), 3);
    assert_eq!(out, live);
}

#[test]
fn emit_with_overrides_the_spawned_values() {
    let effect = rate_effect(0.0, 1.0);
    let mut emitter = emitter();
    let red = Vector4::new(1.0, 0.0, 0.0, 1.0);
    emitter
        .emit_with(
            2,
            TestEmitParams::new()
                .with_position(Vector3::new(1.0, 2.0, 3.0))
                .with_velocity(Vector3::UNIT_X)
                .with_lifetime(0.75)
                .with_size(2.0)
                .with_color(red),
        )
        .unwrap();
    assert_eq!(emitter.pending_emit(), 2);
    step_at(&mut emitter, &effect, 0.25, Vector3::ZERO);
    let particles = read(&emitter);
    assert_eq!(particles.len(), 2);
    for particle in &particles {
        assert!((particle.position - Vector3::new(1.25, 2.0, 3.0)).length() < 1e-5);
        assert_eq!(particle.velocity, Vector3::UNIT_X);
        assert_eq!(particle.lifetime, 0.75);
        assert_eq!(particle.size, 2.0);
        assert_eq!(particle.color, red);
    }
    assert_eq!(emitter.pending_emit(), 0);
}

#[test]
fn emit_with_turns_spins_and_tags_particles_in_their_own_frame() {
    let effect = rate_effect(0.0, 1.0);
    let mut emitter = emitter();
    let start = Quaternion::create_from_axis_angle(Vector3::UNIT_X, 0.5);
    let spin = Vector3::new(0.0, 0.0, 2.0);
    let tag = Vector4::new(1.0, -2.0, 3.0, -4.0);
    emitter
        .emit_with(
            1,
            TestEmitParams::new()
                .with_rotation(start)
                .with_angular_velocity(spin)
                .with_custom_data(tag),
        )
        .unwrap();
    step_at(&mut emitter, &effect, 0.25, Vector3::ZERO);
    step_at(&mut emitter, &effect, 0.25, Vector3::ZERO);

    let particle = read(&emitter)[0];
    let expected = start * glam::Quat::from_scaled_axis((spin * particle.age).to_glam()).to_script();
    assert!(particle.age > 0.25);
    assert!(
        particle.rotation.to_glam().abs_diff_eq(expected.to_glam(), 1e-6),
        "{:?}",
        particle.rotation
    );
    assert_eq!(particle.angular_velocity, spin);
    assert_eq!(particle.custom_data, tag);
}

#[test]
fn a_rotation_modifier_turns_a_3d_particle_about_its_own_y() {
    let mut effect = rate_effect(0.0, 1.0);
    effect.modifiers = vec![crate::effect::ModifierDesc::RotationOverLifetime(
        crate::effect::RotationModifier::new(ParticleValue::constant(0.75)),
    )];
    let mut emitter = emitter();
    let start = Quaternion::create_from_axis_angle(Vector3::UNIT_Z, 0.3);
    emitter
        .emit_with(1, TestEmitParams::new().with_rotation(start))
        .unwrap();
    step_at(&mut emitter, &effect, 0.1, Vector3::ZERO);

    let particle = read(&emitter)[0];
    let expected = start * Quaternion::create_from_axis_angle(Vector3::UNIT_Y, 0.75);
    assert!(
        particle.rotation.to_glam().abs_diff_eq(expected.to_glam(), 1e-6),
        "{:?}",
        particle.rotation
    );
}

#[test]
fn the_texture_sheet_frame_leaves_custom_data_alone() {
    let mut effect = rate_effect(0.0, 1.0);
    effect.modifiers = vec![crate::effect::ModifierDesc::TextureSheetAnimation(
        crate::effect::TextureSheetModifier::new(acacia_core::Vector2Int::new(4, 4)),
    )];
    let mut emitter = emitter();
    let tag = Vector4::new(9.0, 8.0, 7.0, 6.0);
    emitter
        .emit_with(1, TestEmitParams::new().with_custom_data(tag))
        .unwrap();
    step_at(&mut emitter, &effect, 0.5, Vector3::ZERO);

    let mut packed = Vec::new();
    crate::render_gpu::cpu::pack_particles(emitter.particle_buffer(), &mut packed);
    assert!(packed[0].frame > 0.0);
    assert_eq!(packed[0].custom_data, tag.to_array());
    assert_eq!(read(&emitter)[0].custom_data, tag);
}

#[test]
fn set_particles_normalizes_rotations_and_keeps_spins() {
    let effect = rate_effect(0.0, 1.0);
    let mut emitter = emitter();
    step_at(&mut emitter, &effect, 0.0, Vector3::ZERO);
    let mut scaled = TestParticle::new(Vector3::ZERO, Vector3::ZERO, 1.0);
    scaled.rotation = Quaternion::new(0.0, 0.0, 0.0, 2.0);
    scaled.angular_velocity = Vector3::new(0.5, 1.0, -2.0);
    scaled.custom_data = Vector4::new(1.0, 2.0, 3.0, 4.0);
    let mut zero = TestParticle::new(Vector3::UNIT_X, Vector3::ZERO, 1.0);
    zero.rotation = Quaternion::new(0.0, 0.0, 0.0, 0.0);
    assert_eq!(emitter.set_particles(&[scaled, zero]).unwrap(), 2);

    let read = read(&emitter);
    assert_eq!(read[0].rotation, Quaternion::IDENTITY);
    assert_eq!(read[0].angular_velocity, Vector3::new(0.5, 1.0, -2.0));
    assert_eq!(read[0].custom_data, Vector4::new(1.0, 2.0, 3.0, 4.0));
    assert_eq!(read[1].rotation, Quaternion::IDENTITY);
    assert_eq!(read[1].custom_data, Vector4::ZERO);
}

#[test]
fn emit_with_overrides_reach_packed_gpu_particles_for_a_default_effect() {
    let effect = ParticleEffect::default();
    let mut emitter = emitter();
    emitter.stop_with(ParticleStopBehavior::StopEmittingAndClear);
    let red = Vector4::new(1.0, 0.0, 0.0, 1.0);
    emitter
        .emit_with(2, TestEmitParams::new().with_size(2.0).with_color(red))
        .unwrap();
    step_at(&mut emitter, &effect, 0.25, Vector3::ZERO);

    let mut packed = Vec::new();
    crate::render_gpu::cpu::pack_particles(emitter.particle_buffer(), &mut packed);
    assert_eq!(packed.len(), 2);
    for particle in packed {
        assert_eq!(particle.size, 2.0);
        assert_eq!(particle.color, red.to_array());
    }
}

#[test]
fn emit_with_overrides_reach_packed_trail_samples_for_a_default_effect() {
    let mut effect = ParticleEffect::default();
    effect.render.mode = crate::effect::RenderMode::Trail;
    let mut emitter = emitter();
    emitter.stop_with(ParticleStopBehavior::StopEmittingAndClear);
    let red = Vector4::new(1.0, 0.0, 0.0, 1.0);
    emitter
        .emit_with(2, TestEmitParams::new().with_size(2.0).with_color(red))
        .unwrap();
    step_at(&mut emitter, &effect, 0.25, Vector3::ZERO);

    let mut packed = Vec::new();
    let mut trails = Vec::new();
    crate::render_gpu::cpu::pack_particles(emitter.particle_buffer(), &mut packed);
    assert!(crate::render_gpu::cpu::pack_trails(
        emitter.particle_buffer(),
        &mut trails
    ));
    assert_eq!(packed.len(), 2);
    assert_eq!(trails.len(), 2 * crate::buffer::TRAIL_SAMPLES);
    for particle in packed {
        assert_eq!(particle.color, red.to_array());
        assert_eq!(particle.size, 2.0);
    }
}

#[test]
fn emit_with_takes_world_positions_in_a_local_space_effect() {
    let mut effect = rate_effect(0.0, 1.0);
    effect.lifecycle.simulation_space = SimulationSpace::Local;
    let mut emitter = emitter();
    let at = Vector3::new(10.0, 0.0, 0.0);
    // The first step records the emitter transform.
    step_at(&mut emitter, &effect, 0.25, at);
    emitter
        .emit_with(1, TestEmitParams::new().with_position(Vector3::new(11.0, 0.0, 0.0)))
        .unwrap();
    step_at(&mut emitter, &effect, 0.25, at);
    let particles = read(&emitter);
    assert_eq!(particles.len(), 1);
    assert!((particles[0].position - Vector3::new(11.0, 0.0, 0.0)).length() < 1e-5);
    assert!(
        (emitter.particle_buffer().positions()[0] - Vector3::UNIT_X).length() < 1e-5,
        "stored in the emitter's frame"
    );
}

#[test]
fn emit_with_a_shape_offset_adds_the_shape_sample() {
    let mut effect = rate_effect(0.0, 1.0);
    effect.shape = crate::effect::EmitterShapeDesc::Sphere { radius: 1.0 };
    let mut emitter = emitter();
    emitter
        .emit_with(
            8,
            TestEmitParams::new()
                .with_position(Vector3::new(5.0, 0.0, 0.0))
                .with_velocity(Vector3::ZERO)
                .with_apply_shape_to_position(true),
        )
        .unwrap();
    step_at(&mut emitter, &effect, 0.25, Vector3::ZERO);
    for particle in read(&emitter) {
        let offset = particle.position - Vector3::new(5.0, 0.0, 0.0);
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
    let mut emitter = TestCpuSystem::from_ref(AssetRef::new(AssetId::new())).with_auto_play(false);
    assert!(
        !emitter.parameters().has(&ParticleParameter::new("scale")),
        "not loaded yet"
    );
    assert_eq!(emitter.parameters().get_float(&ParticleParameter::new("scale")), None);
    step_at(&mut emitter, &effect, 0.25, Vector3::ZERO);
    assert!(emitter.is_stopped(), "never played");
    assert!(emitter.parameters().has(&ParticleParameter::new("scale")));
    assert_eq!(
        emitter.parameters().get_float(&ParticleParameter::new("scale")),
        Some(1.0)
    );
    assert_eq!(emitter.parameters().get_float(&ParticleParameter::new("missing")), None);
}

#[test]
fn a_paused_system_takes_on_a_swapped_effect() {
    let mut tinted = rate_effect(4.0, 1.0);
    tinted.lifecycle.simulation_space = SimulationSpace::Local;
    tinted
        .parameters
        .push(ParameterDecl::new("tint", ParameterValue::Color(Vector4::ONE)));
    let mut emitter = emitter();
    step_at(&mut emitter, &scaled_effect(), 0.25, Vector3::ZERO);
    assert_eq!(emitter.particle_count(), 1);
    emitter.pause();

    step_at(&mut emitter, &tinted, 0.25, Vector3::ZERO);
    assert!(emitter.is_paused());
    assert!(!emitter.parameters().has(&ParticleParameter::new("scale")));
    assert_eq!(
        emitter.parameters().get_color(&ParticleParameter::new("tint")),
        Some(Vector4::ONE)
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
    emitter
        .parameters_mut()
        .set_float(&ParticleParameter::new("scale"), 3.0)
        .unwrap();
    step_at(&mut emitter, &effect, 0.25, Vector3::ZERO);
    assert_eq!(
        emitter.parameters().get_float(&ParticleParameter::new("scale")),
        Some(3.0)
    );
    assert!(read(&emitter).iter().all(|particle| particle.size == 3.0));

    // A mistyped override is ignored: the default applies.
    emitter.parameters_mut().set_int(&ParticleParameter::new("scale"), 5);
    assert_eq!(
        emitter.parameters().get_float(&ParticleParameter::new("scale")),
        Some(1.0)
    );

    assert!(emitter.parameters_mut().reset(&ParticleParameter::new("scale")));
    assert!(!emitter.parameters_mut().reset(&ParticleParameter::new("scale")));
    assert!(crate::engine::component_kit::ParticleSystemComponent::parameter_overrides(&emitter).is_empty());

    emitter
        .parameters_mut()
        .set_float(&ParticleParameter::new("scale"), 4.0)
        .unwrap();
    emitter
        .parameters_mut()
        .set_bool(&ParticleParameter::new("extra"), true);
    assert_eq!(
        emitter.parameters_mut().get_float(&ParticleParameter::new("scale")),
        Some(4.0)
    );
    assert!(emitter.parameters_mut().has(&ParticleParameter::new("scale")));
    emitter.parameters_mut().clear();
    assert!(crate::engine::component_kit::ParticleSystemComponent::parameter_overrides(&emitter).is_empty());
    assert_eq!(
        emitter.parameters().get_float(&ParticleParameter::new("scale")),
        Some(1.0)
    );
}

#[test]
fn a_color_override_is_stored_linear_and_may_be_hdr() {
    let mut effect = rate_effect(4.0, 1.0);
    effect
        .parameters
        .push(ParameterDecl::new("tint", ParameterValue::Color(Vector4::ONE)));
    let tint = ParticleParameter::new("tint");
    let mut emitter = emitter();
    step_at(&mut emitter, &effect, 0.25, Vector3::ZERO);

    let picked = Color::new(0.5, 0.25, 1.0, 0.75);
    emitter.parameters_mut().set_color(&tint, picked);
    assert_eq!(emitter.parameters().get_color(&tint), Some(picked.to_linear()));

    let hdr = Vector4::new(4.0, 0.5, 2.0, 1.0);
    emitter.parameters_mut().set_color_linear(&tint, hdr).unwrap();
    assert_eq!(emitter.parameters().get_color(&tint), Some(hdr));
    assert_eq!(emitter.parameters().get_vector3(&tint), None, "another type");
}

#[test]
fn a_parameter_that_is_not_finite_is_refused_and_keeps_its_value() {
    let scale = ParticleParameter::new("scale");
    let mut emitter = emitter();
    step_at(&mut emitter, &scaled_effect(), 0.25, Vector3::ZERO);
    let refused = Err(ParticleSystemError::ParameterNotFinite);
    let mut parameters = emitter.parameters_mut();
    parameters.set_float(&scale, 2.0).unwrap();
    assert_eq!(parameters.set_float(&scale, f32::NAN), refused);
    assert_eq!(
        parameters.set_vector2(&scale, Vector2::new(f32::INFINITY, 0.0)),
        refused
    );
    assert_eq!(
        parameters.set_vector3(&scale, Vector3::new(0.0, f32::NAN, 0.0)),
        refused
    );
    assert_eq!(
        parameters.set_color_linear(&scale, Vector4::new(0.0, 0.0, 0.0, f32::NAN)),
        refused
    );
    assert_eq!(parameters.get_float(&scale), Some(2.0));
}

#[test]
fn vector_parameters_read_back_what_was_set() {
    let mut effect = rate_effect(4.0, 1.0);
    effect.parameters = vec![
        ParameterDecl::new("flat", ParameterValue::Vector2(Vector2::ONE)),
        ParameterDecl::new("deep", ParameterValue::Vector3(Vector3::ONE)),
        ParameterDecl::new("count", ParameterValue::Int(1)),
        ParameterDecl::new("on", ParameterValue::Bool(false)),
    ];
    let [flat, deep, count, on] = ["flat", "deep", "count", "on"].map(ParticleParameter::new);
    let mut emitter = emitter();
    step_at(&mut emitter, &effect, 0.25, Vector3::ZERO);
    assert_eq!(emitter.parameters().get_vector2(&flat), Some(Vector2::ONE));
    let mut parameters = emitter.parameters_mut();
    parameters.set_vector2(&flat, Vector2::new(2.0, 3.0)).unwrap();
    parameters.set_vector3(&deep, Vector3::new(4.0, 5.0, 6.0)).unwrap();
    parameters.set_int(&count, 7);
    parameters.set_bool(&on, true);
    assert_eq!(parameters.get_vector2(&flat), Some(Vector2::new(2.0, 3.0)));
    assert_eq!(parameters.get_vector3(&deep), Some(Vector3::new(4.0, 5.0, 6.0)));
    assert_eq!(parameters.get_int(&count), Some(7));
    assert_eq!(parameters.get_bool(&on), Some(true));
}

#[test]
fn a_bad_emit_override_or_particle_is_refused_whole() {
    let mut emitter = emitter();
    for params in [
        TestEmitParams::new().with_position(Vector3::new(f32::NAN, 0.0, 0.0)),
        TestEmitParams::new().with_velocity(Vector3::new(f32::INFINITY, 0.0, 0.0)),
        TestEmitParams::new().with_lifetime(0.0),
        TestEmitParams::new().with_size(-1.0),
        TestEmitParams::new().with_rotation(Quaternion::new(f32::NAN, 0.0, 0.0, 1.0)),
        TestEmitParams::new().with_angular_velocity(Vector3::new(0.0, f32::NAN, 0.0)),
        TestEmitParams::new().with_color(Vector4::new(f32::NAN, 0.0, 0.0, 0.0)),
        TestEmitParams::new().with_custom_data(Vector4::new(0.0, f32::NAN, 0.0, 0.0)),
    ] {
        assert_eq!(
            emitter.emit_with(1, params),
            Err(ParticleSystemError::EmitParamsOutOfRange)
        );
    }
    assert_eq!(emitter.pending_emit(), 0);

    emitter.emit(2);
    step_at(&mut emitter, &rate_effect(0.0, 1.0), 0.1, Vector3::ZERO);
    let live = read(&emitter);
    let mut aged = live[1];
    aged.age = -1.0;
    assert_eq!(
        emitter.set_particles(&[live[0], aged]),
        Err(ParticleSystemError::ParticleOutOfRange)
    );
    assert_eq!(read(&emitter), live);
}

#[test]
fn parameter_overrides_round_trip_through_serde() {
    let mut emitter = emitter();
    emitter
        .parameters_mut()
        .set_float(&ParticleParameter::new("scale"), 2.5)
        .unwrap();
    emitter
        .parameters_mut()
        .set_color(&ParticleParameter::new("tint"), Color::new(1.0, 0.5, 0.0, 1.0));
    emitter.parameters_mut().set_bool(&ParticleParameter::new("on"), true);
    emitter.parameters_mut().set_int(&ParticleParameter::new("count"), -3);
    let value = acacia_binary::to_value(&emitter).expect("serializes");
    let back: TestCpuSystem = acacia_binary::from_value(value).expect("deserializes");
    assert_eq!(
        crate::engine::component_kit::ParticleSystemComponent::parameter_overrides(&back),
        crate::engine::component_kit::ParticleSystemComponent::parameter_overrides(&emitter)
    );
    let kinds: Vec<ValueShape> = crate::engine::component_kit::ParticleSystemComponent::parameter_overrides(&back)
        .iter()
        .map(|(_, value)| value.shape())
        .collect();
    assert_eq!(
        kinds,
        [ValueShape::Float, ValueShape::Color, ValueShape::Bool, ValueShape::Int]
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
    let at = Vector3::new(0.0, 5.0, 0.0);
    step_at(&mut emitter, &effect, 0.25, at);

    let mut particle = TestParticle::new(Vector3::new(1.0, 5.0, 0.0), Vector3::UNIT_Y, 2.0);
    particle.age = 0.5;
    particle.size = 4.0;
    particle.color = Vector4::new(0.0, 1.0, 0.0, 1.0);
    assert_eq!(emitter.set_particles(&[particle, particle]).unwrap(), 2);
    assert_eq!(emitter.particle_count(), 2);
    assert_eq!(read(&emitter), vec![particle, particle]);
    assert!(
        (emitter.particle_buffer().positions()[0] - Vector3::UNIT_X).length() < 1e-5,
        "stored in the emitter's frame"
    );
}

#[test]
fn rewriting_particles_keeps_the_survivors_seeds() {
    let effect = rate_effect(8.0, 10.0);
    let mut emitter = emitter();
    step_at(&mut emitter, &effect, 0.5, Vector3::ZERO);
    let seeds = emitter.particle_buffer().seeds().to_vec();
    assert_eq!(seeds.len(), 4);
    let mut particles = read(&emitter);
    particles.push(TestParticle::new(Vector3::ZERO, Vector3::ZERO, 1.0));
    assert_eq!(emitter.set_particles(&particles).unwrap(), 5);
    let after = emitter.particle_buffer().seeds();
    assert_eq!(&after[..4], &seeds[..]);
    assert!(!seeds.contains(&after[4]), "a new slot gets a fresh seed");

    particles.truncate(2);
    emitter.set_particles(&particles).unwrap();
    assert_eq!(emitter.particle_buffer().seeds(), &seeds[..2]);
}
