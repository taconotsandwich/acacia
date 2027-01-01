//! The handle over either backend reads and drives the system it borrows.

use super::*;
use crate::emitter::control::{ParticleFinishedAction, ParticleSeedMode};
use crate::test_support::components::TestSystem;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, ClockId};

use crate::parameters::{ParameterDecl, ParameterValue, ParticleParameter};
use crate::test_support::{Env, step_env};

/// The settings a handle writes, as its getters read them back.
#[derive(Debug, PartialEq)]
struct Settings {
    effect: AssetId,
    seed: u64,
    seed_mode: ParticleSeedMode,
    max_particles: u32,
    auto_play: bool,
    simulation_speed: f32,
    sort_layer: SortLayer,
    sort_order: SortOrder,
    clock: ClockId,
    finished_action: ParticleFinishedAction,
}

impl Settings {
    fn written(effect: AssetId) -> Self {
        Self {
            effect,
            seed: 7,
            seed_mode: ParticleSeedMode::Random,
            max_particles: 42,
            auto_play: false,
            simulation_speed: 0.5,
            sort_layer: SortLayer::new(2),
            sort_order: SortOrder::new(-3),
            clock: ClockId::REAL,
            finished_action: ParticleFinishedAction::Destroy,
        }
    }

    fn write(&self, system: &mut TestSystem<'_>) {
        system.set_effect(AssetRef::new(self.effect));
        system.set_seed(self.seed);
        system.set_seed_mode(self.seed_mode);
        system.set_max_particles(self.max_particles);
        system.set_auto_play(self.auto_play);
        system.set_simulation_speed(self.simulation_speed).unwrap();
        system.set_sort_layer(self.sort_layer);
        system.set_sort_order(self.sort_order);
        system.set_clock(self.clock);
        system.set_finished_action(self.finished_action);
    }

    fn read(system: &TestSystem<'_>) -> Self {
        Self {
            effect: system.effect().id(),
            seed: system.seed(),
            seed_mode: system.seed_mode(),
            max_particles: system.max_particles(),
            auto_play: system.auto_play(),
            simulation_speed: system.simulation_speed(),
            sort_layer: system.sort_layer(),
            sort_order: system.sort_order(),
            clock: system.clock(),
            finished_action: system.finished_action(),
        }
    }
}

macro_rules! component_settings {
    ($system:expr) => {
        Settings {
            effect: $system.effect().id(),
            seed: $system.seed(),
            seed_mode: $system.seed_mode(),
            max_particles: $system.max_particles(),
            auto_play: $system.auto_play(),
            simulation_speed: $system.simulation_speed(),
            sort_layer: $system.sort_layer(),
            sort_order: $system.sort_order(),
            clock: $system.clock(),
            finished_action: $system.finished_action(),
        }
    };
}

#[test]
fn a_handle_borrows_either_backend_and_names_it() {
    let mut cpu = TestCpuSystem::default();
    let mut gpu = TestGpuSystem::default();
    let cpu_handle = TestSystem::from(&mut cpu);
    assert!(matches!(cpu_handle, TestSystem::Cpu(_)));
    assert_eq!(cpu_handle.backend(), ParticleBackend::Cpu);
    let gpu_handle = TestSystem::from(&mut gpu);
    assert!(matches!(gpu_handle, TestSystem::Gpu(_)));
    assert_eq!(gpu_handle.backend(), ParticleBackend::Gpu);
}

#[test]
fn a_handle_writes_and_reads_the_settings_of_either_backend() {
    let mut cpu = TestCpuSystem::default();
    let mut gpu = TestGpuSystem::default();
    let cpu_settings = Settings::written(AssetId::new());
    let gpu_settings = Settings::written(AssetId::new());

    let mut handle = TestSystem::from(&mut cpu);
    cpu_settings.write(&mut handle);
    assert_eq!(Settings::read(&handle), cpu_settings);
    assert_eq!(component_settings!(cpu), cpu_settings);

    let mut handle = TestSystem::from(&mut gpu);
    gpu_settings.write(&mut handle);
    assert_eq!(Settings::read(&handle), gpu_settings);
    assert_eq!(component_settings!(gpu), gpu_settings);
}

#[test]
fn a_handle_drives_the_playback_of_the_system_it_borrows() {
    let mut gpu = TestGpuSystem::default();
    let mut handle = TestSystem::from(&mut gpu);
    assert!(handle.is_playing());
    assert!(!handle.is_stopped());

    handle.pause();
    assert_eq!(handle.state(), ParticleSystemState::Paused);
    assert!(handle.is_paused());
    assert!(!handle.is_playing());

    handle.play();
    assert_eq!(handle.state(), ParticleSystemState::Playing);

    handle.stop();
    assert_eq!(handle.state(), ParticleSystemState::Finishing);

    handle.stop_with(ParticleStopBehavior::StopEmittingAndClear);
    assert!(handle.is_stopped());
    assert!(handle.is_stopped());

    handle.restart(false);
    assert!(handle.is_playing());
    assert_eq!(gpu.state(), ParticleSystemState::Playing);
}

#[test]
fn a_handle_queues_and_clears_emits() {
    let mut cpu = TestCpuSystem::default();
    let mut handle = TestSystem::from(&mut cpu);
    handle.emit(3);
    handle.emit_with(2, TestEmitParams::new().with_lifetime(2.0)).unwrap();
    assert_eq!(handle.pending_emit(), 5);
    assert_eq!(cpu.pending_emit(), 5);

    let mut handle = TestSystem::from(&mut cpu);
    handle.clear();
    assert_eq!(handle.pending_emit(), 0);
}

#[test]
fn a_handle_steps_the_system_and_reads_its_counts() {
    let effect = crate::test_support::rate_effect(10.0, 1.0);
    let mut cpu = TestCpuSystem::default();
    let mut handle = TestSystem::from(&mut cpu);
    handle
        .simulate_step(&effect, 0.5, Vector3::ZERO, Quaternion::IDENTITY)
        .unwrap();
    assert_eq!(handle.particle_count(), 5);
    assert_eq!(handle.playback_time(), 0.5);
    assert!(handle.is_emitting());
    handle.stop();
    assert!(!handle.is_emitting());

    let mut gpu = TestGpuSystem::default();
    gpu.record_gpu_sample(AliveSample {
        clear_generation: gpu.clear_generation(),
        frame: 1,
        alive: 12,
        children: 4,
    });
    let handle = TestSystem::from(&mut gpu);
    assert_eq!(handle.particle_count(), 12);
    assert_eq!(handle.sub_emitter_particle_count(), 4);
}

#[test]
fn a_handle_queues_a_simulation_the_next_step_runs() {
    let effect = crate::test_support::rate_effect(10.0, 1.0);
    let mut cpu = TestCpuSystem::default();
    TestSystem::from(&mut cpu).simulate(0.5, true).unwrap();
    step_env(&mut cpu, &effect, 0.016, Env::at(Vector3::ZERO));
    assert!(cpu.is_paused());
    assert!(cpu.playback_time() >= 0.5);
}

#[test]
fn a_handle_reads_and_overrides_the_effect_parameters() {
    let mut effect = crate::test_support::rate_effect(4.0, 1.0);
    effect
        .parameters
        .push(ParameterDecl::new("scale", ParameterValue::Float(1.0)));
    let mut cpu = TestCpuSystem::default();
    step_env(&mut cpu, &effect, 0.25, Env::at(Vector3::ZERO));

    let mut handle = TestSystem::from(&mut cpu);
    assert_eq!(
        handle.parameters().get_float(&ParticleParameter::new("scale")),
        Some(1.0)
    );
    handle
        .parameters_mut()
        .set_float(&ParticleParameter::new("scale"), 3.0)
        .unwrap();
    assert_eq!(
        handle.parameters().get_float(&ParticleParameter::new("scale")),
        Some(3.0)
    );
    assert_eq!(cpu.parameters().get_float(&ParticleParameter::new("scale")), Some(3.0));
}
