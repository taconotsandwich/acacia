//! Playback controls: graceful stop, emit while stopped, seeding, speed and
//! seeking.

use super::*;
use crate::emitter::control::{ParticleSeedMode, ParticleStopBehavior};
use crate::emitter::runtime::ParticleSystemExt;
use crate::error::ParticleSystemError;
use acacia_core::AssetId;

use crate::test_support::{Env, rate_effect, step_env};
use crate::value::ParticleValue;

fn emitter() -> TestCpuSystem {
    TestCpuSystem::from_ref(AssetRef::new(AssetId::new()))
}

fn stopped_emitter() -> TestCpuSystem {
    TestCpuSystem::from_ref(AssetRef::new(AssetId::new())).with_auto_play(false)
}

fn step(emitter: &mut TestCpuSystem, effect: &ParticleEffect, dt: f32) {
    step_env(emitter, effect, dt, Env::at(Vector3::ZERO));
}

fn lifetimes(emitter: &TestCpuSystem) -> Vec<f32> {
    let mut particles = Vec::new();
    emitter.particles_into(&mut particles);
    particles.iter().map(|particle| particle.lifetime).collect()
}

#[test]
fn a_graceful_stop_lets_the_live_particles_finish() {
    let effect = rate_effect(10.0, 1.0);
    let mut emitter = emitter();
    step(&mut emitter, &effect, 0.5);
    assert_eq!(emitter.particle_count(), 5);

    emitter.stop();
    assert_eq!(emitter.state(), ParticleSystemState::Finishing);
    assert!(!emitter.is_emitting());
    assert!(!emitter.is_stopped());
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.particle_count(), 5, "nothing new spawns");

    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.particle_count(), 0);
    assert_eq!(
        emitter.state(),
        ParticleSystemState::Finishing,
        "the step that reported the deaths does not finish yet"
    );
    assert!(!emitter.take_finished());

    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.state(), ParticleSystemState::Stopped);
    assert!(emitter.take_finished());
    assert!(!emitter.take_finished(), "reported once");
}

#[test]
fn an_immediate_stop_clears_without_finishing() {
    let effect = rate_effect(10.0, 1.0);
    let mut emitter = emitter();
    step(&mut emitter, &effect, 0.5);
    emitter.stop_with(ParticleStopBehavior::StopEmittingAndClear);
    assert_eq!(emitter.state(), ParticleSystemState::Stopped);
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
    assert_eq!(emitter.state(), ParticleSystemState::Finishing);
    step(&mut emitter, &effect, 0.5);
    assert_eq!(emitter.particle_count(), 0);
    step(&mut emitter, &effect, 0.5);
    assert_eq!(emitter.state(), ParticleSystemState::Stopped);
    assert!(emitter.take_finished());
}

#[test]
fn emit_while_stopped_spawns_then_finishes() {
    let effect = rate_effect(10.0, 0.5);
    let mut emitter = stopped_emitter();
    emitter.emit(3);
    assert_eq!(emitter.state(), ParticleSystemState::Finishing);
    step(&mut emitter, &effect, 0.25);
    assert_eq!(
        emitter.particle_count(),
        3,
        "only the emitted particles: the timeline does not emit"
    );
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.particle_count(), 0);
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.state(), ParticleSystemState::Stopped);
    assert!(emitter.take_finished());
}

#[test]
fn play_while_finishing_emits_again_and_keeps_the_live_particles() {
    let effect = rate_effect(10.0, 1.0);
    let mut emitter = emitter();
    step(&mut emitter, &effect, 0.5);
    emitter.stop();
    emitter.play();
    assert_eq!(emitter.state(), ParticleSystemState::Playing);
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.particle_count(), 7);
    let seeds: std::collections::HashSet<u32> = emitter.particle_buffer().seeds().iter().copied().collect();
    assert_eq!(seeds.len(), 7, "new particles do not repeat live seeds");
}

#[test]
fn a_paused_finishing_emitter_resumes_finishing() {
    let effect = rate_effect(10.0, 1.0);
    let mut emitter = emitter();
    step(&mut emitter, &effect, 0.5);
    emitter.stop();
    emitter.pause();
    assert_eq!(emitter.state(), ParticleSystemState::Paused);
    step(&mut emitter, &effect, 0.5);
    assert_eq!(emitter.particle_count(), 5);
    emitter.play();
    assert_eq!(emitter.state(), ParticleSystemState::Finishing);
}

#[test]
fn a_fixed_seed_replays_and_a_random_seed_varies() {
    let mut effect = rate_effect(40.0, 1.0);
    effect.initial.lifetime = ParticleValue::range(0.5, 1.5);
    let mut emitter = emitter();
    emitter.set_seed(7);
    step(&mut emitter, &effect, 0.25);
    let first = lifetimes(&emitter);
    assert_eq!(first.len(), 10);

    emitter.restart(false);
    step(&mut emitter, &effect, 0.25);
    assert_eq!(lifetimes(&emitter), first, "a fixed seed replays");

    emitter.set_seed_mode(ParticleSeedMode::Random);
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
    emitter.set_simulation_speed(2.0).unwrap();
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.playback_time(), 0.5);
    assert_eq!(emitter.particle_count(), 5);

    emitter.set_simulation_speed(0.0).unwrap();
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.playback_time(), 0.5);
}

#[test]
fn a_time_a_system_cannot_run_at_is_refused() {
    let mut emitter = emitter();
    for bad in [-1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(
            emitter.set_simulation_speed(bad),
            Err(ParticleSystemError::SimulationSpeedOutOfRange)
        );
        assert_eq!(emitter.simulate(bad, true), Err(ParticleSystemError::SecondsOutOfRange));
        assert_eq!(
            emitter.simulate_step(&rate_effect(1.0, 1.0), bad, Vector3::ZERO, Quaternion::IDENTITY),
            Err(ParticleSystemError::SecondsOutOfRange)
        );
    }
    assert_eq!(emitter.simulation_speed(), 1.0);
    for (position, rotation) in [
        (Vector3::new(f32::NAN, 0.0, 0.0), Quaternion::IDENTITY),
        (Vector3::ZERO, Quaternion::new(0.0, 0.0, 0.0, 0.0)),
    ] {
        assert_eq!(
            emitter.simulate_step(&rate_effect(1.0, 1.0), 0.1, position, rotation),
            Err(ParticleSystemError::PoseOutOfRange)
        );
    }
}

#[test]
fn simulate_runs_the_queued_time_and_pauses() {
    let effect = rate_effect(10.0, 10.0);
    let mut emitter = stopped_emitter();
    emitter.simulate(1.0, true).unwrap();
    assert_eq!(emitter.state(), ParticleSystemState::Playing);
    // Runs even on a frame that passes no time.
    step(&mut emitter, &effect, 0.0);
    assert_eq!(emitter.state(), ParticleSystemState::Paused);
    assert!((emitter.playback_time() - 1.0).abs() < 1e-4);
    assert!((9..=10).contains(&emitter.particle_count()));

    step(&mut emitter, &effect, 0.25);
    let count = emitter.particle_count();
    assert!((9..=10).contains(&count), "paused afterwards");

    // Without restart it continues from where it is.
    emitter.simulate(0.5, false).unwrap();
    step(&mut emitter, &effect, 0.25);
    assert!((emitter.playback_time() - 1.5).abs() < 1e-4);

    // A restart starts over, dropping what was queued before it.
    emitter.simulate(5.0, false).unwrap();
    emitter.simulate(0.5, true).unwrap();
    step(&mut emitter, &effect, 0.25);
    assert!((emitter.playback_time() - 0.5).abs() < 1e-4);
    assert!((4..=5).contains(&emitter.particle_count()));
}

#[test]
fn a_stopped_emitter_seeks_from_the_start() {
    let effect = rate_effect(10.0, 10.0);
    let mut emitter = stopped_emitter();
    emitter.simulate(0.5, false).unwrap();
    step(&mut emitter, &effect, 0.25);
    assert_eq!(emitter.state(), ParticleSystemState::Paused);
    assert!((emitter.playback_time() - 0.5).abs() < 1e-4);
}

#[test]
fn rate_over_distance_emits_only_while_emitting_after_delay() {
    let mut effect = rate_effect(0.0, 10.0);
    effect.lifecycle.start_delay = ParticleValue::constant(1.0);
    effect.emission.rate_over_distance = ParticleValue::constant(10.0);

    let mut emitter = emitter();
    step_env(&mut emitter, &effect, 0.2, Env::at(Vector3::ZERO));
    assert_eq!(emitter.particle_count(), 0);

    step_env(&mut emitter, &effect, 0.2, Env::at(Vector3::UNIT_X));
    assert_eq!(emitter.particle_count(), 0, "start delay blocks distance rate");

    step_env(&mut emitter, &effect, 0.6, Env::at(Vector3::UNIT_X));
    assert_eq!(emitter.particle_count(), 0);

    step_env(&mut emitter, &effect, 0.1, Env::at(Vector3::new(2.0, 0.0, 0.0)));
    assert_eq!(emitter.particle_count(), 10);

    emitter.stop();
    step_env(&mut emitter, &effect, 0.1, Env::at(Vector3::new(3.0, 0.0, 0.0)));
    assert_eq!(emitter.particle_count(), 10, "stopped emission ignores distance");
}

#[test]
fn rate_over_distance_uses_its_own_random_channel() {
    use crate::emitter::playback::{PlanInputs, Playback, SpawnBatch};
    use crate::random::{ParticleRandom, channel, event_seed};

    let mut effect = rate_effect(0.0, 10.0);
    effect.emission.rate_over_distance = ParticleValue::range(10.0, 100.0);
    let compiled = CompiledEffect::compile(&effect);
    let mut playback = Playback::new(true);
    let mut out = Vec::<SpawnBatch>::new();
    let seed = 42;
    playback.plan(
        &compiled,
        PlanInputs {
            seed,
            parameters: &[],
            dt: 0.1,
            lod_scale: 1.0,
            moved: 1.0,
            pending: 0,
        },
        &mut out,
    );
    let random = ParticleRandom::new(event_seed(seed, channel::RATE + 1, 1));
    let expected = random.range(0, 10.0, 100.0).floor() as u32;
    assert_eq!(
        out,
        vec![SpawnBatch {
            count: expected,
            x: 0.0
        }]
    );
}

#[test]
fn repeating_delayed_burst_fires_at_each_scheduled_interval() {
    let mut effect = rate_effect(0.0, 10.0);
    effect.lifecycle.duration = Some(2.0);
    effect.lifecycle.looping = false;
    effect.emission.bursts = vec![Burst::repeating(0.5, 3, 3, 0.25)];

    let mut emitter = emitter();
    let expected = [0, 0, 3, 6, 6, 9];
    for expected_count in expected {
        step(&mut emitter, &effect, 0.2);
        assert_eq!(emitter.particle_count(), expected_count);
    }
}

#[test]
fn a_frame_that_moves_no_distance_keeps_the_distance_carry() {
    let mut effect = rate_effect(0.0, 10.0);
    effect.emission.rate_over_distance = ParticleValue::constant(1.0);
    effect.lod = Some(crate::lod::LodConfig {
        near: 10.0,
        far: 50.0,
        factor: f32::INFINITY,
    });

    let at = |position, distance| Env {
        distance: Some(distance),
        ..Env::at(position)
    };
    let mut emitter = emitter();

    // First step seeds the emitter's previous transform (`moved == 0`).
    step_env(&mut emitter, &effect, 0.1, at(Vector3::ZERO, 5.0));
    assert_eq!(emitter.particle_count(), 0);

    // Move 0.5 in the full LOD band (`scale == 1.0`) for a 0.5 fractional carry.
    step_env(&mut emitter, &effect, 0.1, at(Vector3::new(0.5, 0.0, 0.0), 5.0));
    assert_eq!(emitter.particle_count(), 0);

    // Stay still in the reduced LOD band (`scale == inf`): carry must survive.
    step_env(&mut emitter, &effect, 0.1, at(Vector3::new(0.5, 0.0, 0.0), 25.0));
    assert_eq!(emitter.particle_count(), 0);

    // Moving another 0.5 at full LOD completes the 1.0 carry and spawns once.
    step_env(&mut emitter, &effect, 0.1, at(Vector3::new(1.0, 0.0, 0.0), 5.0));
    assert_eq!(emitter.particle_count(), 1);
}

#[test]
fn partial_start_delay_consumes_entire_step_without_emitting() {
    let mut effect = rate_effect(10.0, 1.0);
    effect.lifecycle.start_delay = ParticleValue::Constant(1.0);
    let mut emitter = emitter();

    step(&mut emitter, &effect, 0.2);

    assert_eq!(emitter.particle_count(), 0);
}

#[test]
fn burst_seed_mixes_cycle_and_fire_index_above_16_bits() {
    let mut advance = rate_effect(0.0, 1.0);
    advance.lifecycle.duration = Some(0.5);
    advance.lifecycle.looping = true;

    let mut with_burst = advance.clone();
    with_burst.lifecycle.max_particles = 2_000;
    with_burst.emission.bursts = vec![Burst {
        time: 0.0,
        count: ParticleValue::range(10.0, 1000.0),
        cycles: 65_537,
        interval: 0.25 / 65_536.0,
        probability: 1.0,
    }];

    let mut emitter = emitter();
    emitter.set_seed(42);

    step(&mut emitter, &advance, 0.5);
    step(&mut emitter, &advance, 0.25);
    step(&mut emitter, &with_burst, 0.1);

    assert_eq!(emitter.particle_count(), 471);
}
