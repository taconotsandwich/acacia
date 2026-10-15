//! Playback controls: graceful stop, emit while stopped, seeding, speed and
//! seeking.

use super::*;
use acacia_core::AssetId;

use crate::test_support::{rate_effect, step_env, Env};
use crate::value::ParticleValue;

fn emitter() -> ParticleSystem3D {
    ParticleSystem3D::from_ref(AssetRef::new(AssetId::new()))
}

fn stopped_emitter() -> ParticleSystem3D {
    ParticleSystem3D::from_authored(
        AssetRef::new(AssetId::new()),
        ParticleBackend::Cpu,
        0,
        0,
        false,
    )
}

fn step(emitter: &mut ParticleSystem3D, effect: &ParticleEffect, dt: f32) {
    step_env(emitter, effect, dt, Env::at(Vec3::ZERO));
}

fn lifetimes(emitter: &ParticleSystem3D) -> Vec<f32> {
    let mut particles = Vec::new();
    emitter.read_particles(&mut particles).expect("CPU emitter");
    particles.iter().map(|particle| particle.lifetime).collect()
}

#[test]
fn a_graceful_stop_lets_the_live_particles_finish() {
    let effect = rate_effect(10.0, 1.0);
    let mut emitter = emitter();
    step(&mut emitter, &effect, 0.5);
    assert_eq!(emitter.particle_count(), 5);

    emitter.stop();
    assert_eq!(emitter.state(), EmitterState::Finishing);
    assert!(!emitter.is_emitting());
    assert!(emitter.is_alive());
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.particle_count(), 5, "nothing new spawns");

    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.particle_count(), 0);
    assert_eq!(
        emitter.state(),
        EmitterState::Finishing,
        "the step that reported the deaths does not finish yet"
    );
    assert!(!emitter.take_finished());

    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.state(), EmitterState::Stopped);
    assert!(emitter.take_finished());
    assert!(!emitter.take_finished(), "reported once");
}

#[test]
fn an_immediate_stop_clears_without_finishing() {
    let effect = rate_effect(10.0, 1.0);
    let mut emitter = emitter();
    step(&mut emitter, &effect, 0.5);
    emitter.stop_with(StopBehavior::StopEmittingAndClear);
    assert_eq!(emitter.state(), EmitterState::Stopped);
    assert_eq!(emitter.particle_count(), 0);
    step(&mut emitter, &effect, 0.5);
    assert!(!emitter.take_finished());
}

#[test]
fn a_non_looping_effect_finishes_on_its_own() {
    let mut effect = rate_effect(10.0, 1.0);
    effect.lifecycle.duration = Some(0.5);
    effect.lifecycle.looping = false;
    let mut emitter = emitter();
    step(&mut emitter, &effect, 0.5);
    assert_eq!(emitter.particle_count(), 5);
    assert_eq!(emitter.state(), EmitterState::Finishing);
    step(&mut emitter, &effect, 0.5);
    assert_eq!(emitter.particle_count(), 0);
    step(&mut emitter, &effect, 0.5);
    assert_eq!(emitter.state(), EmitterState::Stopped);
    assert!(emitter.take_finished());
}

#[test]
fn emit_while_stopped_spawns_then_finishes() {
    let effect = rate_effect(10.0, 0.5);
    let mut emitter = stopped_emitter();
    emitter.emit(3);
    assert_eq!(emitter.state(), EmitterState::Finishing);
    step(&mut emitter, &effect, 0.25);
    assert_eq!(
        emitter.particle_count(),
        3,
        "only the emitted particles: the timeline does not emit"
    );
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.particle_count(), 0);
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.state(), EmitterState::Stopped);
    assert!(emitter.take_finished());
}

#[test]
fn play_while_finishing_emits_again_and_keeps_the_live_particles() {
    let effect = rate_effect(10.0, 1.0);
    let mut emitter = emitter();
    step(&mut emitter, &effect, 0.5);
    emitter.stop();
    emitter.play();
    assert_eq!(emitter.state(), EmitterState::Playing);
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.particle_count(), 7);
    let seeds: std::collections::HashSet<u32> =
        emitter.particles().seeds().iter().copied().collect();
    assert_eq!(seeds.len(), 7, "new particles do not repeat live seeds");
}

#[test]
fn a_paused_finishing_emitter_resumes_finishing() {
    let effect = rate_effect(10.0, 1.0);
    let mut emitter = emitter();
    step(&mut emitter, &effect, 0.5);
    emitter.stop();
    emitter.pause();
    assert_eq!(emitter.state(), EmitterState::Paused);
    step(&mut emitter, &effect, 0.5);
    assert_eq!(emitter.particle_count(), 5);
    emitter.play();
    assert_eq!(emitter.state(), EmitterState::Finishing);
}

#[test]
fn a_fixed_seed_replays_and_a_random_seed_varies() {
    let mut effect = rate_effect(40.0, 1.0);
    effect.initial.lifetime = ParticleValue::range(0.5, 1.5);
    let mut emitter = emitter();
    emitter.seed = 7;
    step(&mut emitter, &effect, 0.25);
    let first = lifetimes(&emitter);
    assert_eq!(first.len(), 10);

    emitter.restart(false);
    step(&mut emitter, &effect, 0.25);
    assert_eq!(lifetimes(&emitter), first, "a fixed seed replays");

    emitter.seed_mode = SeedMode::Random;
    emitter.restart(false);
    step(&mut emitter, &effect, 0.25);
    let random = lifetimes(&emitter);
    assert_ne!(random, first);

    emitter.restart(true);
    step(&mut emitter, &effect, 0.25);
    assert_eq!(lifetimes(&emitter), random, "keep_seed replays the play");

    emitter.restart(false);
    step(&mut emitter, &effect, 0.25);
    assert_ne!(lifetimes(&emitter), random);
}

#[test]
fn simulation_speed_scales_the_frame_time() {
    let effect = rate_effect(10.0, 10.0);
    let mut emitter = emitter();
    emitter.simulation_speed = 2.0;
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.playback_time(), 0.5);
    assert_eq!(emitter.particle_count(), 5);

    emitter.simulation_speed = 0.0;
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.playback_time(), 0.5);
    emitter.simulation_speed = f32::NAN;
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.playback_time(), 0.5);
    emitter.simulation_speed = -1.0;
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.playback_time(), 0.5);
}

#[test]
fn simulate_runs_the_queued_time_and_pauses() {
    let effect = rate_effect(10.0, 10.0);
    let mut emitter = stopped_emitter();
    emitter.simulate(1.0, true);
    assert_eq!(emitter.state(), EmitterState::Playing);
    // Runs even on a frame that passes no time.
    step(&mut emitter, &effect, 0.0);
    assert_eq!(emitter.state(), EmitterState::Paused);
    assert!((emitter.playback_time() - 1.0).abs() < 1e-4);
    assert!((9..=10).contains(&emitter.particle_count()));

    step(&mut emitter, &effect, 0.25);
    let count = emitter.particle_count();
    assert!((9..=10).contains(&count), "paused afterwards");

    // Without restart it continues from where it is.
    emitter.simulate(0.5, false);
    step(&mut emitter, &effect, 0.25);
    assert!((emitter.playback_time() - 1.5).abs() < 1e-4);

    // A restart starts over, dropping what was queued before it.
    emitter.simulate(5.0, false);
    emitter.simulate(0.5, true);
    step(&mut emitter, &effect, 0.25);
    assert!((emitter.playback_time() - 0.5).abs() < 1e-4);
    assert!((4..=5).contains(&emitter.particle_count()));
}

#[test]
fn a_stopped_emitter_seeks_from_the_start() {
    let effect = rate_effect(10.0, 10.0);
    let mut emitter = stopped_emitter();
    emitter.simulate(0.5, false);
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.state(), EmitterState::Paused);
    assert!((emitter.playback_time() - 0.5).abs() < 1e-4);
}
