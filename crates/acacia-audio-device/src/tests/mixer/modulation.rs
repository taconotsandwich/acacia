use crate::*;
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_effects::CurveShape;
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

use acacia_audio_clock::{AudioAutomationPoint, AudioAutomationTarget};
use acacia_audio_core::{AudioBusId, AudioError, clip::AudioClip};
use acacia_audio_effects::{effects::AudioEffectConfig, effects::AudioEffectKind};
use acacia_audio_mixer::config::AudioVcaConfig;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioBusConfig, config::AudioMixerSettings, event::snapshot::AudioSnapshot,
    state::options::AudioPlayOptions,
};
use acacia_audio_voice::{
    voice::modulation::AudioLfoWaveform, voice::modulation::AudioModulation,
    voice::modulation::AudioModulationCombination, voice::modulation::AudioModulationTarget,
    voice::modulation::AudioModulator, voice::modulation::AudioModulatorOwner, voice::modulation::MAX_MODULATORS,
};
use acacia_benchmark_support::counting_alloc::measure_memory_operations;
use std::sync::Arc;

#[path = "modulation/sidechain.rs"]
mod sidechain;

struct Harness {
    audio: AudioState,
    mixer: AudioMixer,
    engine: MixerEngine,
    rx: crossbeam_channel::Receiver<AudioCommand>,
}

fn config() -> AudioMixerSettings {
    AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        sample_rate: 1000,
        buffer_size: 4,
        buses: vec![
            AudioBusConfig {
                name: "A".into(),
                id: Some(1),
                ..Default::default()
            },
            AudioBusConfig {
                name: "Aux".into(),
                id: Some(2),
                ..Default::default()
            },
            AudioBusConfig {
                name: "Silent".into(),
                id: Some(3),
                volume_db: -80.0,
                ..Default::default()
            },
            AudioBusConfig {
                name: "Silent/Key".into(),
                id: Some(9),
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

impl Harness {
    fn new(config: AudioMixerSettings, capacity: usize) -> Self {
        let (tx, rx) = crossbeam_channel::bounded(capacity);
        let audio = AudioState::new(tx, &config);
        let mut engine = MixerEngine::new_from_config(&config);
        engine
            .prepare_render(acacia_audio_core::RenderLimits::new(4, 1), 1000)
            .unwrap();
        engine.clock = audio.clock_handle();
        let mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
        let mut result = Self {
            audio,
            mixer,
            engine,
            rx,
        };
        result.play(AudioBusId::from_raw(1), &[1.0; 4]);
        result.drain();
        result
    }
    fn play(&mut self, bus: AudioBusId, samples: &[f32]) {
        let clip = AudioClip::buffered(
            Arc::from(samples),
            1000,
            1,
            samples.len() as u64,
            samples.len() as f64 / 1000.0,
        );
        self.audio
            .play(
                &clip,
                &AudioPlayOptions {
                    bus,
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
    }
    fn drain(&mut self) {
        while let Ok(command) = self.rx.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
    }
    fn install(&mut self, slot: usize, modulator: AudioModulator) -> AudioModulation {
        self.mixer
            .set_modulator(AudioBusId::from_raw(1), slot, Some(modulator))
            .unwrap()
            .unwrap()
    }
    fn render(&mut self, output: &mut [f32]) {
        let memory = measure_memory_operations(|| {
            self.drain();
            self.engine.render(output, output.len(), 1, 1000);
            self.engine.advance_clock(output.len() as u64);
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    }
    fn samples<const N: usize>(&mut self) -> [f32; N] {
        let mut output = [0.0; N];
        self.render(&mut output);
        output
    }
}

fn constant(value: f32) -> AudioModulator {
    AudioModulator::Random {
        min: value,
        max: value,
        rate_hz: 0.0,
        seed: 0,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}
fn saw() -> AudioModulator {
    AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Saw,
        frequency_hz: 250.0,
        phase: 0.0,
        min: 0.0,
        max: 1.0,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}
fn close(actual: f32, expected: f32) {
    assert!((actual - expected).abs() < 1e-5, "{actual} != {expected}");
}
fn close_samples<const N: usize>(actual: [f32; N], expected: [f32; N]) {
    for (actual, expected) in actual.into_iter().zip(expected) {
        close(actual, expected);
    }
}
fn point(value: f32) -> AudioAutomationPoint {
    AudioAutomationPoint {
        dsp_sample: 0,
        value,
        shape: CurveShape::Linear,
    }
}

#[test]
fn bus_modulation_sources_preserve_phase_and_seed_across_callback_sizes() {
    for source in [
        saw(),
        AudioModulator::Random {
            min: 0.0,
            max: 1.0,
            rate_hz: 125.0,
            seed: 57,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        },
        AudioModulator::Ahdsr {
            attack_seconds: 0.004,
            hold_seconds: 0.003,
            decay_seconds: 0.005,
            sustain: 0.3,
            release_seconds: 0.004,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        },
    ] {
        let render = |chunk| {
            let mut h = Harness::new(config(), 64);
            h.install(0, source);
            let mut output = [0.0; 128];
            for block in output.chunks_mut(chunk) {
                h.render(block);
            }
            output
        };
        let expected = render(1);
        for chunk in [3, 4, 64, 128] {
            assert_eq!(render(chunk), expected);
        }
        if source == saw() {
            for (frame, value) in expected.iter().enumerate() {
                close(*value, (frame % 4) as f32 / 4.0);
            }
        }
    }
}

#[test]
fn bus_modulation_combines_after_clock_gain_before_snapshot_and_vca() {
    let mut config = config();
    config.buses[0].vca = Some("Group".into());
    config.vcas.push(AudioVcaConfig {
        name: "Group".into(),
        volume_db: -6.0206,
    });
    let mut h = Harness::new(config, 64);
    h.mixer
        .set_bus_volume(AudioBusId::from_raw(1), 0.8, AudioFade::IMMEDIATE)
        .unwrap();
    let curve = h
        .mixer
        .schedule_automation(AudioAutomationTarget::BusGain(AudioBusId::from_raw(1)), &[point(0.5)])
        .unwrap();
    let multiply = h.install(0, constant(0.5));
    let add = h.install(1, constant(0.1).with_combination(AudioModulationCombination::Add));
    h.mixer
        .register_snapshot(&AudioSnapshot {
            name: "quiet".into(),
            priority: 1,
            bus_volumes: vec![("A".into(), -6.0206)],
            effect_params: vec![],
            fade_in_seconds: 0.0,
            fade_out_seconds: 0.0,
        })
        .unwrap();
    h.mixer.activate_snapshot("quiet", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    close(h.samples::<1>()[0], 0.075);
    let replace = h.install(2, constant(0.6).with_combination(AudioModulationCombination::Replace));
    close(h.samples::<1>()[0], 0.15);
    h.mixer
        .set_modulator(AudioBusId::from_raw(1), replace.slot(), None)
        .unwrap();
    h.mixer
        .set_modulator(AudioBusId::from_raw(1), add.slot(), None)
        .unwrap();
    h.mixer
        .set_modulator(AudioBusId::from_raw(1), multiply.slot(), None)
        .unwrap();
    close(h.samples::<1>()[0], 0.1);
    h.mixer.cancel_automation(curve).unwrap();
    h.mixer.deactivate_snapshot("quiet", AudioFade::IMMEDIATE).unwrap();
    h.mixer.update_snapshots().unwrap();
    close(h.samples::<1>()[0], 0.4);
    assert_eq!(h.mixer.bus_volume(AudioBusId::from_raw(1)), Some(0.8));
}

#[test]
fn bus_modulation_pause_freezes_phase_and_mute_and_solo_do_not() {
    let mut h = Harness::new(config(), 64);
    h.install(0, saw());
    assert_eq!(h.samples::<2>(), [0.0, 0.25]);
    h.mixer.set_bus_paused(AudioBusId::MASTER, true).unwrap();
    assert_eq!(h.samples::<7>(), [0.0; 7]);
    h.mixer.set_bus_paused(AudioBusId::MASTER, false).unwrap();
    assert_eq!(h.samples::<1>(), [0.5]);
    h.mixer.set_bus_muted(AudioBusId::from_raw(1), true).unwrap();
    assert_eq!(h.samples::<2>(), [0.0; 2]);
    h.mixer.set_bus_muted(AudioBusId::from_raw(1), false).unwrap();
    assert_eq!(h.samples::<1>(), [0.25]);
    h.mixer.set_bus_soloed(AudioBusId::from_raw(2), true).unwrap();
    assert_eq!(h.samples::<3>(), [0.0; 3]);
    h.mixer.set_bus_soloed(AudioBusId::from_raw(2), false).unwrap();
    assert_eq!(h.samples::<1>(), [0.25]);
}

#[test]
fn bus_modulation_envelopes_release_from_current_level_and_restart_in_place() {
    let mut h = Harness::new(config(), 64);
    let definition = AudioModulator::Ahdsr {
        attack_seconds: 0.004,
        hold_seconds: 0.0,
        decay_seconds: 0.0,
        sustain: 1.0,
        release_seconds: 0.004,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    };
    let handle = h.install(0, definition);
    assert_eq!(handle.owner(), AudioModulatorOwner::Bus);
    assert_eq!((handle.bus(), handle.voice()), (Some(AudioBusId::MUSIC), None));
    close_samples(h.samples::<2>(), [0.0, 0.25]);
    h.mixer.release_modulator(handle).unwrap();
    close_samples(h.samples::<2>(), [0.5, 0.375]);
    h.mixer.release_modulator(handle).unwrap();
    close_samples(h.samples::<3>(), [0.25, 0.125, 0.0]);
    h.mixer.restart_modulator(handle).unwrap();
    close_samples(h.samples::<2>(), [0.0, 0.25]);
    assert_eq!(h.mixer.modulator(handle).unwrap(), definition);
    assert_eq!(
        h.mixer.modulator_handle(AudioBusId::from_raw(1), 0).unwrap(),
        Some(handle)
    );
}

#[test]
fn bus_modulation_effects_keep_clock_curves_bypass_and_order() {
    let mut h = Harness::new(config(), 64);
    let gain = h
        .mixer
        .add_effect(AudioBusId::from_raw(1), &AudioEffectConfig::Gain { gain_db: 0.0 })
        .unwrap();
    h.mixer
        .add_effect(AudioBusId::from_raw(1), &AudioEffectConfig::Gain { gain_db: 0.0 })
        .unwrap();
    let curve = h
        .mixer
        .schedule_automation(
            AudioAutomationTarget::EffectParameter {
                effect: gain,
                parameter: acacia_audio_effects::effects::params::AudioGainParam::GainDb.into(),
            },
            &[point(-6.0)],
        )
        .unwrap();
    let handle = h.install(
        0,
        saw()
            .with_target(AudioModulationTarget::EffectParameter {
                slot: gain.slot(),
                parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Gain, 0),
                amount: 4.0,
            })
            .with_combination(AudioModulationCombination::Add),
    );
    for frame in 0..7 {
        if frame == 2 {
            h.mixer.move_effect(gain, 1).unwrap();
        }
        close(h.samples::<1>()[0], 10.0_f32.powf((-6.0 + (frame % 4) as f32) / 20.0));
    }
    h.mixer.set_effect_bypass(gain, true).unwrap();
    assert_eq!(h.samples::<2>(), [1.0; 2]);
    h.mixer.set_effect_bypass(gain, false).unwrap();
    close(h.samples::<1>()[0], 10.0_f32.powf(-5.0 / 20.0));
    h.mixer.set_effect_param(gain, 0, -3.0).unwrap();
    h.mixer
        .set_modulator(AudioBusId::from_raw(1), handle.slot(), None)
        .unwrap();
    close(h.samples::<1>()[0], 10.0_f32.powf(-6.0 / 20.0));
    h.mixer.cancel_automation(curve).unwrap();
    close(h.samples::<1>()[0], 10.0_f32.powf(-3.0 / 20.0));
}

#[test]
fn bus_modulation_sends_use_their_own_taps_and_clock_curve() {
    let mut h = Harness::new(config(), 64);
    h.mixer
        .set_bus_volume(AudioBusId::from_raw(1), 0.5, AudioFade::IMMEDIATE)
        .unwrap();
    for tap in [AudioSendTap::PreFader, AudioSendTap::PostFader] {
        h.mixer
            .set_send(AudioBusId::from_raw(1), AudioBusId::from_raw(2), 0.5, tap)
            .unwrap();
    }
    h.install(
        0,
        constant(0.2)
            .with_target(AudioModulationTarget::SendLevel {
                bus: AudioBusId::from_raw(2),
                tap: AudioSendTap::PreFader,
            })
            .with_combination(AudioModulationCombination::Replace),
    );
    h.install(
        1,
        constant(0.3)
            .with_target(AudioModulationTarget::SendLevel {
                bus: AudioBusId::from_raw(2),
                tap: AudioSendTap::PostFader,
            })
            .with_combination(AudioModulationCombination::Add),
    );
    let curve = h
        .mixer
        .schedule_automation(
            AudioAutomationTarget::BusSend {
                source: AudioBusId::from_raw(1),
                destination: AudioBusId::from_raw(2),
                tap: AudioSendTap::PostFader,
            },
            &[point(0.4)],
        )
        .unwrap();
    close(h.samples::<1>()[0], 0.5 + 0.2 + 0.5 * (0.5 * 0.4 + 0.3));
    h.mixer.cancel_automation(curve).unwrap();
    close(h.samples::<1>()[0], 1.1);
}

#[test]
fn bus_modulation_absent_sends_keep_advancing_without_creating_routes() {
    for chunk in [1, 3, 4, 64] {
        let mut h = Harness::new(config(), 64);
        h.mixer.set_bus_muted(AudioBusId::from_raw(1), true).unwrap();
        h.install(
            0,
            saw().with_target(AudioModulationTarget::SendLevel {
                bus: AudioBusId::from_raw(2),
                tap: AudioSendTap::PreFader,
            }),
        );
        assert_eq!(h.samples::<3>(), [0.0; 3]);
        h.mixer
            .set_send(
                AudioBusId::from_raw(1),
                AudioBusId::from_raw(2),
                1.0,
                AudioSendTap::PreFader,
            )
            .unwrap();
        let mut output = [0.0; 9];
        for block in output.chunks_mut(chunk) {
            h.render(block);
        }
        for (i, value) in output.iter().enumerate() {
            close(*value, ((i + 3) % 4) as f32 / 4.0);
        }
        h.mixer
            .remove_send(AudioBusId::from_raw(1), AudioBusId::from_raw(2), AudioSendTap::PreFader)
            .unwrap();
        assert_eq!(h.samples::<5>(), [0.0; 5]);
        h.mixer
            .set_send(
                AudioBusId::from_raw(1),
                AudioBusId::from_raw(2),
                1.0,
                AudioSendTap::PreFader,
            )
            .unwrap();
        assert_eq!(h.samples::<1>(), [0.25]);
    }
}

#[test]
fn bus_modulation_queue_failure_stale_handles_and_unsupported_targets_are_rejected() {
    let mut h = Harness::new(config(), 1);
    let handle = h.install(0, saw());
    assert!(matches!(
        h.mixer.set_modulator(AudioBusId::from_raw(1), 0, None),
        Err(AudioError::CommandQueueFull)
    ));
    assert!(matches!(
        h.mixer.restart_modulator(handle),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(
        h.mixer.modulator_handle(AudioBusId::from_raw(1), 0).unwrap(),
        Some(handle)
    );
    h.samples::<1>();
    assert!(h.mixer.release_modulator(handle).is_err());
    for definition in [
        saw()
            .with_target(AudioModulationTarget::Pan)
            .with_combination(AudioModulationCombination::Add),
        saw().with_target(AudioModulationTarget::PlaybackRate),
        saw()
            .with_target(AudioModulationTarget::Transposition { amount: 1.0 })
            .with_combination(AudioModulationCombination::Add),
        saw().with_target(AudioModulationTarget::SendLevel {
            bus: AudioBusId::from_raw(1),
            tap: AudioSendTap::PreFader,
        }),
        saw().with_target(AudioModulationTarget::SendLevel {
            bus: AudioBusId::from_raw(999),
            tap: AudioSendTap::PreFader,
        }),
    ] {
        assert!(
            h.mixer
                .set_modulator(AudioBusId::from_raw(1), 0, Some(definition))
                .is_err()
        );
    }
    assert!(h.rx.is_empty());
    assert!(
        h.mixer
            .set_modulator(AudioBusId::from_raw(1), MAX_MODULATORS, None)
            .is_err()
    );
    assert!(h.audio.modulator(handle).is_err());
    let replacement = h.install(0, saw());
    assert_ne!(handle, replacement);
    assert!(h.mixer.modulator(handle).is_err());
    assert!(h.mixer.restart_modulator(handle).is_err());
    assert!(h.mixer.release_modulator(handle).is_err());
    h.samples::<1>();
    h.mixer
        .set_modulator(AudioBusId::from_raw(1), replacement.slot(), None)
        .unwrap();
    h.samples::<1>();
    assert!(h.mixer.modulator(replacement).is_err());
}
