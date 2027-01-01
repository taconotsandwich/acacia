use crate::parameters::{ParameterDecl, ParameterValue, ParticleParameter};
use std::sync::Arc;

use acacia_core::{AssetId, AssetRef, Quaternion, Vector3, Vector4};

use crate::compiled::CompiledEffect;
use crate::effect::{Burst, ParticleEffect};
#[cfg(not(target_arch = "wasm32"))]
use crate::gpu::AliveSample;
use crate::gpu::GpuFramePlan;
use crate::simulate::core::StepInputs;
use crate::space::EmitterTransform;
use crate::sub_emitter::TriggerPoint;
use crate::test_support::events::{TestCollisionEvent, TestDeathEvent};

use super::control::ParticleStopBehavior;
use super::runtime::{ParticleSystemComponent, ParticleSystemExt};
use super::*;
use crate::{ParticleFinishedAction, ParticleSeedMode};

use crate::test_support::components::{TestCpuSystem, TestEmitParams, TestGpuSystem, TestParticle};

mod test_helpers;
use acacia_loader::Handle;

use crate::test_support::rate_effect;
use crate::value::ParticleValue;

/// The component these tests drive. Every system shares one emitter core,
/// so the tests hold for each; this one exists in every particle build.
type Emitter = TestCpuSystem;

/// The GPU system of [`Emitter`]'s dimension, for the frame-plan tests.
type GpuEmitter = TestGpuSystem;

/// A `Point` effect emitting `rate` particles per second at speed 1, each
/// living long enough to outlast the test.
fn moving_effect(rate: f32, max_particles: u32) -> ParticleEffect {
    let mut effect = rate_effect(rate, 1000.0);
    effect.initial.speed = ParticleValue::constant(1.0);
    effect.lifecycle.max_particles = max_particles;
    effect
}

/// Run one frame of an unrotated emitter at the origin and take the GPU
/// plan it recorded.
fn gpu_plan(
    emitter: &mut GpuEmitter,
    effect: &ParticleEffect,
    dt: f32,
    visible: bool,
    budget: Option<&mut crate::budget::VfxBudget>,
) -> GpuFramePlan {
    let compiled = CompiledEffect::compile(effect);
    let transform = EmitterTransform::default();
    let capacity = emitter.capacity_for(compiled.lifecycle.max_particles);
    let mut inputs = StepInputs::standalone(transform, emitter.seed(), capacity);
    inputs.visible = visible;
    inputs.budget = budget;
    emitter.simulate_compiled(&compiled, dt, inputs);
    emitter.take_gpu_plan()
}

/// One standalone step of an unrotated emitter at the origin.
fn step(emitter: &mut Emitter, effect: &ParticleEffect, dt: f32) {
    emitter
        .simulate_step(effect, dt, Default::default(), Default::default())
        .unwrap();
}

/// Particles a plan releases across its steps.
fn planned_spawns(plan: &GpuFramePlan) -> u32 {
    plan.steps.iter().map(|step| step.spawn).sum()
}

#[test]
fn emitter_state_default_is_playing() {
    assert_eq!(ParticleSystemState::default(), ParticleSystemState::Playing);
}

#[test]
fn backend_default_is_cpu() {
    assert_eq!(ParticleBackend::default(), ParticleBackend::Cpu);
}

#[test]
fn the_lifecycle_enums_keep_their_defaults() {
    assert_eq!(ParticleStopBehavior::default(), ParticleStopBehavior::StopEmitting);
    assert_eq!(ParticleSeedMode::default(), ParticleSeedMode::Fixed);
    assert_eq!(ParticleFinishedAction::default(), ParticleFinishedAction::None);
}

#[test]
fn new_records_effect_id_and_starts_playing() {
    let id = AssetId::new();
    let emitter = Emitter::new(Handle::new(id));
    assert_eq!(emitter.effect().id(), id);
    assert!(emitter.is_playing());
    assert!(!emitter.is_paused());
    assert!(emitter.auto_play());
    assert_eq!(emitter.particle_count(), 0);
}

#[test]
fn taking_event_buffers_preserves_internal_capacity() {
    let mut emitter = Emitter::new(Handle::new(AssetId::new()));

    emitter.core_mut().death_events.reserve(4);
    let death_capacity = emitter.core().death_events.capacity();
    emitter
        .core_mut()
        .death_events
        .push(crate::test_support::events::TestDeathEvent::new(
            Vector3::ONE,
            Vector3::ZERO,
            1.0,
        ));

    let deaths = emitter.take_death_events();
    assert_eq!(deaths.len(), 1);
    assert!(emitter.core().death_events.is_empty());
    assert_eq!(emitter.core().death_events.capacity(), death_capacity);

    emitter.core_mut().collision_events.reserve(4);
    let collision_capacity = emitter.core().collision_events.capacity();
    emitter
        .core_mut()
        .collision_events
        .push(crate::test_support::events::TestCollisionEvent::new(
            Vector3::ZERO,
            Vector3::UNIT_Y,
            None,
        ));

    let collisions = emitter.take_collision_events();
    assert_eq!(collisions.len(), 1);
    assert!(emitter.core().collision_events.is_empty());
    assert_eq!(emitter.core().collision_events.capacity(), collision_capacity);
}

#[test]
fn draining_event_buffers_preserves_internal_capacity() {
    let mut emitter = Emitter::new(Handle::new(AssetId::new()));

    emitter.core_mut().death_events.reserve(4);
    let death_capacity = emitter.core().death_events.capacity();
    emitter
        .core_mut()
        .death_events
        .push(crate::test_support::events::TestDeathEvent::new(
            Vector3::ONE,
            Vector3::ZERO,
            1.0,
        ));

    let deaths = emitter.drain_death_events().count();
    assert_eq!(deaths, 1);
    assert!(emitter.core().death_events.is_empty());
    assert_eq!(emitter.core().death_events.capacity(), death_capacity);

    emitter.core_mut().collision_events.reserve(4);
    let collision_capacity = emitter.core().collision_events.capacity();
    emitter
        .core_mut()
        .collision_events
        .push(crate::test_support::events::TestCollisionEvent::new(
            Vector3::ZERO,
            Vector3::UNIT_Y,
            None,
        ));

    let collisions = emitter.drain_collision_events().count();
    assert_eq!(collisions, 1);
    assert!(emitter.core().collision_events.is_empty());
    assert_eq!(emitter.core().collision_events.capacity(), collision_capacity);
}

#[test]
fn state_machine_play_pause_stop_restart() {
    let mut emitter = Emitter::new(Handle::new(AssetId::new()));
    emitter.set_max_particles(16);

    // new -> playing
    assert!(emitter.is_playing());

    // emit queues particles for the next simulate step (no immediate spawn).
    emitter.emit(4);
    assert_eq!(emitter.pending_emit(), 4);
    emitter.pause();
    assert!(emitter.is_paused());
    assert!(!emitter.is_playing());
    // Pause retains both live particles and the pending queue.
    assert_eq!(emitter.pending_emit(), 4);

    // An immediate stop: not playing, particles cleared and pending queue
    // reset.
    emitter.stop_with(ParticleStopBehavior::StopEmittingAndClear);
    assert!(!emitter.is_playing());
    assert_eq!(emitter.state(), ParticleSystemState::Stopped);
    assert_eq!(emitter.particle_count(), 0);
    assert_eq!(emitter.pending_emit(), 0);

    // emit while stopped queues the particles and runs the emitter without
    // its own emission.
    emitter.emit(4);
    assert_eq!(emitter.pending_emit(), 4);
    assert_eq!(emitter.state(), ParticleSystemState::Finishing);

    // restart -> playing again, the queue dropped.
    emitter.restart(false);
    assert!(emitter.is_playing());
    assert_eq!(emitter.particle_count(), 0);
    assert_eq!(emitter.pending_emit(), 0);
    emitter.emit(2);
    assert_eq!(emitter.pending_emit(), 2);
}

#[test]
fn emit_while_stopped_runs_the_emitter_until_its_particles_die() {
    let mut emitter = Emitter::new(Handle::new(AssetId::new()));
    emitter.stop_with(ParticleStopBehavior::StopEmittingAndClear);
    emitter.emit(4);
    assert_eq!(emitter.pending_emit(), 4);
    assert_eq!(emitter.state(), ParticleSystemState::Finishing);
    assert!(!emitter.is_emitting());
    assert!(!emitter.is_stopped());
}

#[test]
fn clear_resets_particles_accumulator_and_pending() {
    let mut emitter = Emitter::new(Handle::new(AssetId::new()));
    emitter.set_max_particles(8);
    emitter.emit(3);
    emitter.clear();
    assert_eq!(emitter.particle_count(), 0);
    assert_eq!(emitter.pending_emit(), 0);
}

#[test]
fn emitter_clock_defaults_to_game_and_follows_its_setters() {
    let cutscene = acacia_core::ClockId::new("cutscene").unwrap();
    let mut emitter = Emitter::new(Handle::new(AssetId::new()));
    assert_eq!(emitter.clock(), acacia_core::ClockId::GAME);
    emitter.set_clock(acacia_core::ClockId::REAL);
    assert_eq!(emitter.clock(), acacia_core::ClockId::REAL);
    let emitter = emitter.with_clock(cutscene);
    assert_eq!(emitter.clock(), cutscene);
}

#[test]
fn emitter_serde_round_trip_authored_fields() {
    let id = AssetId::new();
    let mut emitter = Emitter::from_ref(AssetRef::new(id));
    emitter.set_seed(42);
    emitter.set_max_particles(512);
    emitter.set_auto_play(false);
    let cutscene = acacia_core::ClockId::new("cutscene").unwrap();
    emitter.set_clock(cutscene);

    let json = serde_json::to_string(&emitter).expect("serialize");
    let parsed: Emitter = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(parsed.effect().id(), id);
    assert_eq!(parsed.seed(), 42);
    assert_eq!(parsed.max_particles(), 512);
    assert!(!parsed.auto_play());
    assert_eq!(parsed.clock(), cutscene);
    // Runtime-only fields rebuild from the authored data: `auto_play = false`
    // deserializes to a Stopped (non-playing) emitter, not Playing.
    assert_eq!(parsed.particle_count(), 0);
    assert!(!parsed.is_playing());
    assert_eq!(parsed.state(), ParticleSystemState::Stopped);
}

#[test]
fn auto_play_true_default_starts_playing() {
    // The default (and `new`/`from_ref`) keep auto_play = true -> Playing.
    let emitter = Emitter::default();
    assert!(emitter.auto_play());
    assert!(emitter.is_playing());
    assert_eq!(emitter.state(), ParticleSystemState::Playing);
}

/// Round-trip an emitter through JSON with `auto_play` set as requested.
/// Serializing a real emitter avoids hardcoding the (Uuid-string) `effect`
/// wire format; the runtime `state` is rebuilt from `auto_play` on the way
/// back in.
fn deserialize_emitter_with_auto_play(auto_play: bool) -> Emitter {
    let mut emitter = Emitter::default();
    emitter.set_auto_play(auto_play);
    let json = serde_json::to_string(&emitter).expect("serialize");
    serde_json::from_str(&json).expect("deserialize")
}

#[test]
fn auto_play_false_deserializes_to_non_playing() {
    // A node/asset authored with auto_play = false must NOT auto-start: it
    // deserializes straight into a non-playing (Stopped) state.
    let emitter = deserialize_emitter_with_auto_play(false);
    assert!(!emitter.auto_play());
    assert!(!emitter.is_playing());
    assert_eq!(emitter.state(), ParticleSystemState::Stopped);
}

#[test]
fn auto_play_false_emits_nothing_until_play() {
    // Build an auto_play = false emitter (via the serialized path) and an
    // effect that would spawn briskly. Until Play() is called the simulate
    // step is gated off, so no particles appear; after Play() it emits.
    let mut emitter = deserialize_emitter_with_auto_play(false);
    emitter.set_max_particles(64);
    let effect = moving_effect(100.0, 64);

    // Not playing -> simulate is a no-op, nothing spawns.
    assert!(!emitter.is_playing());
    step(&mut emitter, &effect, 0.1);
    assert_eq!(emitter.particle_count(), 0);

    // After Play() the emitter spawns on the next step.
    emitter.play();
    assert!(emitter.is_playing());
    step(&mut emitter, &effect, 0.1);
    assert!(emitter.particle_count() > 0);
}

#[test]
fn auto_play_true_emits_immediately() {
    // The default auto_play = true emitter spawns on the first step without
    // any explicit Play() call.
    let mut emitter = Emitter::new(Handle::new(AssetId::new()));
    emitter.set_max_particles(64);
    assert!(emitter.is_playing());
    let effect = moving_effect(100.0, 64);
    step(&mut emitter, &effect, 0.1);
    assert!(emitter.particle_count() > 0);
}

// -----------------------------------------------------------------------
// GPU frame plans (the CPU timeline, recorded for the GPU executor)
// -----------------------------------------------------------------------

fn gpu_emitter() -> GpuEmitter {
    let mut emitter = GpuEmitter::new(Handle::new(AssetId::new()));
    assert!(emitter.is_playing(), "the fixture starts its timeline");
    emitter.set_max_particles(1000);
    emitter
}

#[test]
fn a_gpu_system_runs_nothing_on_the_cpu() {
    let mut emitter = gpu_emitter();
    let plan = gpu_plan(&mut emitter, &moving_effect(100.0, 1000), 0.1, true, None);
    assert!(!plan.is_empty());
    assert!(emitter.core().particles.is_empty(), "the device runs the step");
}

#[test]
fn each_system_reports_its_backend() {
    assert_eq!(Emitter::BACKEND, ParticleBackend::Cpu);
    assert_eq!(GpuEmitter::BACKEND, ParticleBackend::Gpu);
}

#[test]
fn gpu_plans_release_the_cpu_rate() {
    // rate 100, dt 0.01 => exactly 1 spawn per step, as on the CPU.
    let mut emitter = gpu_emitter();
    let effect = moving_effect(100.0, 1000);
    let mut total = 0u32;
    for frame in 1..=100 {
        let plan = gpu_plan(&mut emitter, &effect, 0.01, true, None);
        assert_eq!(plan.frame, frame, "each planned frame is numbered");
        total += planned_spawns(&plan);
    }
    assert_eq!(total, 100);
    assert_eq!(emitter.core().particles.count(), 0, "the CPU buffer stays empty");
}

#[test]
fn gpu_plans_include_bursts_and_queued_emits() {
    let mut emitter = gpu_emitter();
    emitter.emit(7);
    let mut effect = moving_effect(0.0, 1000);
    effect.emission.bursts = vec![Burst::once(0.0, 50)];
    let plan = gpu_plan(&mut emitter, &effect, 0.016, true, None);
    assert_eq!(planned_spawns(&plan), 57, "burst plus the queued emit");
    assert_eq!(emitter.pending_emit(), 0);
    let plan = gpu_plan(&mut emitter, &effect, 0.016, true, None);
    assert_eq!(planned_spawns(&plan), 0, "the burst fired once");
}

#[test]
fn gpu_plans_respect_the_global_budget() {
    // Spawns are throttled exactly as on the CPU; nothing alive is killed.
    let mut emitter = gpu_emitter();
    let effect = moving_effect(1000.0, 1000);
    let mut budget = crate::budget::VfxBudget::with_global_budget(30);
    budget.begin_frame();
    let plan = gpu_plan(&mut emitter, &effect, 0.1, true, Some(&mut budget));
    assert_eq!(planned_spawns(&plan), 30);
    assert_eq!(budget.frame_remaining(), 0);
}

#[test]
fn a_paused_gpu_emitter_plans_nothing() {
    let mut emitter = gpu_emitter();
    emitter.pause();
    assert!(emitter.is_paused());
    let plan = gpu_plan(&mut emitter, &moving_effect(100.0, 1000), 0.1, true, None);
    assert!(plan.is_empty());
}

#[test]
fn a_culled_gpu_emitter_freezes_when_off_screen_simulation_is_off() {
    let mut emitter = gpu_emitter();
    let mut effect = moving_effect(100.0, 1000);
    effect.culling.simulate_off_screen = false;
    let plan = gpu_plan(&mut emitter, &effect, 0.1, false, None);
    assert!(plan.is_empty());
    assert_eq!(emitter.playback_time(), 0.0);
}

#[test]
fn a_time_zero_burst_fires_once_across_a_zero_dt_first_frame() {
    // The engine delivers dt == 0 on the first frame; it plans nothing, and
    // the next frame fires the burst exactly once.
    const N: u32 = 50;
    let mut emitter = gpu_emitter();
    let mut effect = moving_effect(0.0, 1000);
    effect.emission.bursts = vec![Burst::once(0.0, N)];
    let plan = gpu_plan(&mut emitter, &effect, 0.0, true, None);
    assert_eq!(planned_spawns(&plan), 0);
    assert_eq!(emitter.playback_time(), 0.0);
    let plan = gpu_plan(&mut emitter, &effect, 0.016, true, None);
    assert_eq!(planned_spawns(&plan), N);
    let plan = gpu_plan(&mut emitter, &effect, 0.016, true, None);
    assert_eq!(planned_spawns(&plan), 0, "a one-shot burst never re-fires");
}

#[test]
fn gpu_plans_skip_a_bad_dt_and_keep_the_queue() {
    let mut emitter = gpu_emitter();
    emitter.emit(9);
    let effect = moving_effect(1000.0, 1000);
    for bad in [0.0_f32, -0.5, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
        let plan = gpu_plan(&mut emitter, &effect, bad, true, None);
        assert_eq!(planned_spawns(&plan), 0, "dt = {bad} releases nothing");
        assert_eq!(emitter.playback_time(), 0.0, "dt = {bad} keeps the clock");
        assert_eq!(emitter.pending_emit(), 9, "dt = {bad} keeps the queue");
    }
    let plan = gpu_plan(&mut emitter, &effect, 0.016, true, None);
    assert_eq!(planned_spawns(&plan), 16 + 9);
    assert_eq!(emitter.pending_emit(), 0);
}

#[test]
fn gpu_plans_clamp_a_huge_dt() {
    let mut emitter = gpu_emitter();
    let plan = gpu_plan(&mut emitter, &moving_effect(0.0, 1000), 1000.0, true, None);
    let planned: f32 = plan.steps.iter().map(|step| step.dt).sum();
    assert!((planned - crate::simulate::core::MAX_DELTA_SECS).abs() < 1e-5);
    assert_eq!(emitter.playback_time(), crate::simulate::core::MAX_DELTA_SECS);
}

#[test]
fn a_gpu_emitter_counts_what_the_device_reported() {
    let mut emitter = gpu_emitter();
    assert_eq!(emitter.particle_count(), 0);
    emitter.record_gpu_sample(AliveSample {
        clear_generation: emitter.clear_generation(),
        frame: 3,
        alive: 12,
        children: 4,
    });
    assert_eq!(emitter.particle_count(), 12);
    assert_eq!(emitter.sub_emitter_particle_count(), 4);
    // An older readback never replaces a newer one.
    emitter.record_gpu_sample(AliveSample {
        clear_generation: emitter.clear_generation(),
        frame: 2,
        alive: 1,
        children: 0,
    });
    assert_eq!(emitter.particle_count(), 12);
}

/// [`TestEmitParams`](crate::TestEmitParams) or its 2D twin, for [`GpuEmitter`].
type GpuEmitParams = crate::test_support::components::TestEmitParams;

/// A one-shot effect: `count` particles at the start, living `lifetime`.
fn burst_once(count: u32, lifetime: f32) -> ParticleEffect {
    let mut effect = rate_effect(0.0, lifetime);
    effect.emission.bursts = vec![Burst::once(0.0, count)];
    effect.lifecycle.duration = Some(0.1);
    effect.lifecycle.looping = false;
    effect
}

/// Submit 0.1 s frames, with no readback, until the GPU emitter stops: the
/// seconds that took, or `None` within ten seconds.
fn seconds_to_finish(emitter: &mut GpuEmitter, effect: &ParticleEffect) -> Option<f32> {
    for frame in 1..=100 {
        let plan = gpu_plan(emitter, effect, 0.1, true, None);
        gpu_completion::submit(emitter, plan);
        if emitter.is_stopped() {
            return Some(frame as f32 * 0.1);
        }
    }
    None
}

#[test]
fn without_readbacks_a_gpu_system_waits_out_its_effects_lifetime() {
    let mut emitter = gpu_emitter();
    let finished = seconds_to_finish(&mut emitter, &burst_once(5, 0.5)).expect("finishes");
    assert!(finished > 0.5, "finished after {finished} s");
    assert!(finished < 1.0, "and not much later ({finished} s)");
}

#[test]
fn without_readbacks_a_gpu_system_waits_out_an_emit_lifetime() {
    let mut emitter = gpu_emitter();
    emitter.emit_with(1, GpuEmitParams::new().with_lifetime(3.0)).unwrap();
    let finished = seconds_to_finish(&mut emitter, &burst_once(5, 0.5)).expect("finishes");
    assert!(finished > 3.0, "finished after {finished} s");
}

#[test]
fn without_readbacks_a_parameter_bound_lifetime_finishes_after_its_value() {
    let mut effect = burst_once(5, 0.5);
    effect
        .parameters
        .push(ParameterDecl::new("life", ParameterValue::Float(0.25)));
    effect.initial.lifetime = ParticleValue::binding("life");
    let mut emitter = gpu_emitter();
    emitter
        .parameters_mut()
        .set_float(&ParticleParameter::new("life"), 2.0)
        .unwrap();
    let finished = seconds_to_finish(&mut emitter, &effect).expect("finishes");
    assert!(finished > 2.0, "finished after {finished} s");
    assert!(emitter.parameters_mut().reset(&ParticleParameter::new("life")));
    emitter.restart(true);
    let reset = seconds_to_finish(&mut emitter, &effect).expect("the reset lifetime finishes");
    assert!(
        reset < 1.0,
        "the effect's default lifetime applies after reset ({reset} s)"
    );
}

#[test]
fn without_readbacks_a_gpu_system_waits_for_its_sub_emitters() {
    let mut parent = burst_once(5, 0.5);
    parent.sub_emitters = vec![crate::effect::SubEmitterDesc::new(
        crate::effect::SubEmitterEventDesc::Death,
        AssetRef::new(AssetId::new()),
        1,
    )];
    let effect = CompiledEffect::compile(&parent);
    let child = Arc::new(CompiledEffect::compile(&rate_effect(0.0, 1.5)));
    let mut emitter = gpu_emitter();
    let transform = EmitterTransform::default();
    let capacity = emitter.capacity_for(effect.lifecycle.max_particles);
    let mut finished = None;
    for frame in 1..=100 {
        let inputs = StepInputs::standalone(transform, emitter.seed(), capacity);
        emitter.simulate_compiled(&effect, 0.1, inputs);
        emitter.simulate_sub_emitters(&effect, &[Some(Arc::clone(&child))], 0.1, None);
        let plan = emitter.take_gpu_plan();
        gpu_completion::submit(&mut emitter, plan);
        if emitter.is_stopped() {
            finished = Some(frame as f32 * 0.1);
            break;
        }
    }
    let finished = finished.expect("finishes");
    assert!(
        finished > 2.0,
        "the parent's 0.5 s and the child's 1.5 s ({finished} s)"
    );
}

#[test]
fn a_stale_readback_does_not_finish_a_gpu_system() {
    let mut emitter = gpu_emitter();
    let effect = burst_once(5, 2.0);
    gpu_plan(&mut emitter, &effect, 0.1, true, None);
    // A count from before the burst says nothing about the burst.
    emitter.record_gpu_sample(AliveSample {
        clear_generation: emitter.clear_generation(),
        frame: 0,
        alive: 0,
        children: 0,
    });
    gpu_plan(&mut emitter, &effect, 0.1, true, None);
    assert_ne!(emitter.state(), ParticleSystemState::Stopped);
    // One taken after it, counting none, does.
    emitter.record_gpu_sample(AliveSample {
        clear_generation: emitter.clear_generation(),
        frame: 2,
        alive: 0,
        children: 0,
    });
    gpu_plan(&mut emitter, &effect, 0.1, true, None);
    assert_eq!(emitter.state(), ParticleSystemState::Stopped);
}

mod access;
mod capacity_routing;
mod gpu_completion;
mod handle;
mod lifecycle;
