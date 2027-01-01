use crate::AudioState;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_core::{AudioBusId, AudioVoiceId, clip::AudioClip};
use acacia_audio_effects::{effects::AudioEffectConfig, effects::AudioEffectKind};
#[cfg(test)]
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{
    command::AudioCommand, config::AudioBusConfig, config::AudioMixerSettings, state::options::AudioPlayOptions,
};
use acacia_audio_voice::{
    voice::modulation::AudioModulationCombination, voice::modulation::AudioModulationTarget,
    voice::modulation::AudioModulator, voice::modulation::ModulatorInternal, voice::preset::AudioPreset,
    voice::routing::VoiceSend,
};
use std::sync::Arc;

fn source(invert: bool) -> AudioModulator {
    AudioModulator::Sidechain {
        key_bus: AudioBusId::from_raw(9),
        attack_seconds: 0.0,
        release_seconds: 0.0,
        floor_db: -20.0,
        ceiling_db: 0.0,
        min: 0.0,
        max: 1.0,
        inverted: invert,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}

struct Harness {
    audio: AudioState,
    engine: MixerEngine,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
    voice: AudioVoiceId,
    key: AudioVoiceId,
}

impl Harness {
    fn new(mut options: acacia_audio_mixer_control::preset::PresetPlayOptions, signal: &[f32]) -> Self {
        let config = AudioMixerSettings {
            mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
            sample_rate: 1000,
            buffer_size: 64,
            buses: vec![
                AudioBusConfig {
                    name: "Silent".into(),
                    id: Some(41),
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
        };
        let (sender, receiver) = crossbeam_channel::bounded(32);
        let mut audio = AudioState::new(sender, &config);
        let engine = MixerEngine::new_from_config(&config);
        assert_eq!(audio.modulation_latency_frames(), 64);
        let clip = AudioClip::buffered(
            Arc::from(signal),
            1000,
            1,
            signal.len() as u64,
            signal.len() as f64 / 1000.0,
        );
        options.options.looping = true;
        let voice = audio.play(&clip, &options).unwrap();
        let pulses: Vec<f32> = (0..19).map(|i| f32::from(i == 13)).collect();
        let clip = AudioClip::buffered(Arc::from(pulses), 1000, 1, 19, 0.019);
        // Create the key after the target, so evaluation cannot rely on voice order.
        let key = audio
            .play(
                &clip,
                &AudioPlayOptions {
                    bus: AudioBusId::from_raw(9),
                    looping: true,
                    ..Default::default()
                },
            )
            .unwrap();
        Self {
            audio,
            engine,
            receiver,
            voice,
            key,
        }
    }

    fn render(&mut self, output: &mut [f32]) {
        while let Ok(command) = self.receiver.try_recv() {
            self.engine.apply_command(command).unwrap();
        }
        let memory = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
            self.engine.render(output, output.len(), 1, 1000);
            self.engine.advance_clock(output.len() as u64);
        });
        assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    }
}

fn options(
    target: AudioModulationTarget,
    source: AudioModulator,
) -> acacia_audio_mixer_control::preset::PresetPlayOptions {
    acacia_audio_mixer_control::preset::PresetPlayOptions {
        options: AudioPlayOptions::default(),
        preset: Some(AudioPreset {
            modulators: vec![Some(source.with_target(target).with_combination(
                if matches!(target, AudioModulationTarget::EffectParameter { .. }) {
                    AudioModulationCombination::Add
                } else {
                    AudioModulationCombination::Multiply
                },
            ))],
            ..Default::default()
        }),
    }
}

#[test]
fn sidechain_volume_tracks_key_samples_with_fixed_latency_across_callback_sizes() {
    for invert in [false, true] {
        for chunk in [1, 3, 64, 512, 1200] {
            let mut h = Harness::new(options(AudioModulationTarget::Volume, source(invert)), &[0.1; 4]);
            let mut output = [0.0; 1200];
            for block in output.chunks_mut(chunk) {
                h.render(block);
            }
            for (frame, sample) in output.iter().enumerate() {
                let pulse = frame >= 64 && (frame - 64) % 19 == 13;
                assert!(
                    (*sample - if pulse != invert { 0.1 } else { 0.0 }).abs() < 1e-6,
                    "frame {frame}, chunk {chunk}: {sample}"
                );
            }
        }
    }
}

#[test]
fn downstream_self_keys_use_fixed_delay_without_render_order_dependence() {
    let render = |chunk| {
        let source = AudioModulator::Sidechain {
            key_bus: AudioBusId::MASTER,
            attack_seconds: 0.0,
            release_seconds: 0.0,
            floor_db: -20.0,
            ceiling_db: 0.0,
            min: 0.5,
            max: 1.0,
            inverted: false,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        };
        let mut h = Harness::new(options(AudioModulationTarget::Volume, source), &[1.0; 4]);
        let mut output = [0.0; 512];
        for block in output.chunks_mut(chunk) {
            h.render(block);
        }
        assert_eq!(&output[..64], &[0.5; 64]);
        let second = 0.5 + 0.5 * ((20.0 * 0.5_f32.log10() + 20.0) / 20.0);
        assert!(output[64..128].iter().all(|value| (*value - second).abs() < 1e-6));
        assert!(
            output
                .iter()
                .all(|value| value.is_finite() && (0.5..=1.0).contains(value))
        );
        output
    };
    let expected = render(1);
    for chunk in [3, 64, 512] {
        assert_eq!(render(chunk), expected);
    }
}

#[test]
fn sidechain_history_invalidates_old_samples_on_clock_gaps_and_resize() {
    let mut history = acacia_audio_mixer::mixer::sidechain::SidechainHistory::default();
    assert_eq!(history.delayed(0), 0.0);
    history
        .prepare(4, 1, &acacia_audio_core::AudioMemory::default())
        .unwrap();
    history.record(&[1.0, 2.0, 3.0, 4.0], 1, 0);
    assert_eq!(
        (0..8).map(|sample| history.delayed(sample)).collect::<Vec<_>>(),
        [0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.0, 4.0]
    );
    history.record(&[5.0, 6.0], 1, 4);
    assert_eq!(
        (4..10).map(|sample| history.delayed(sample)).collect::<Vec<_>>(),
        [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
    );
    history.record(&[9.0], 1, 100);
    assert_eq!(history.delayed(103), 0.0);
    assert_eq!(history.delayed(104), 9.0);
    history
        .prepare(8, 2, &acacia_audio_core::AudioMemory::default())
        .unwrap();
    assert_eq!(history.delayed(108), 0.0);
    history.record(&[f32::MAX, -f32::MAX], 2, 101);
    assert_eq!(history.delayed(109), f32::MAX);
    history.reset();
    assert_eq!(history.delayed(109), 0.0);
}

#[test]
fn sidechain_effect_and_send_targets_read_the_same_delayed_key() {
    for send in [false, true] {
        for chunk in [1, 3, 64, 512] {
            let target = if send {
                AudioModulationTarget::SendLevel {
                    bus: AudioBusId::MASTER,
                    tap: AudioSendTap::PreFader,
                }
            } else {
                AudioModulationTarget::EffectParameter {
                    slot: 0,
                    parameter: acacia_audio_effects::engine::effect_parameter(AudioEffectKind::Gain, 0),
                    amount: -20.0,
                }
            };
            let mut options = options(target, source(false));
            if send {
                options.options.bus = AudioBusId::from_raw(41);
                options.preset.as_mut().unwrap().sends = vec![VoiceSend {
                    bus: AudioBusId::MASTER,
                    tap: AudioSendTap::PreFader,
                    level: 0.5,
                }];
            } else {
                options.preset.as_mut().unwrap().effects = vec![AudioEffectConfig::Gain { gain_db: 0.0 }.into()];
            }
            let mut h = Harness::new(options, &[0.1; 4]);
            let mut output = [0.0; 512];
            for block in output.chunks_mut(chunk) {
                h.render(block);
            }
            for (frame, sample) in output.iter().enumerate() {
                let pulse = frame >= 64 && (frame - 64) % 19 == 13;
                let expected = if send {
                    if pulse { 0.05 } else { 0.0 }
                } else if pulse {
                    0.01
                } else {
                    0.1
                };
                assert!(
                    (*sample - expected).abs() < 1e-6,
                    "frame {frame}: {sample} != {expected}"
                );
            }
        }
    }
}

#[test]
fn sidechain_pitch_envelope_has_identical_audio_and_progress_across_callbacks() {
    let render = |chunk| {
        let source = AudioModulator::Sidechain {
            key_bus: AudioBusId::from_raw(9),
            attack_seconds: 0.004,
            release_seconds: 0.02,
            floor_db: -40.0,
            ceiling_db: 0.0,
            min: 0.5,
            max: 2.0,
            inverted: false,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        };
        let signal: Vec<_> = (0..97).map(|i| (i as f32 * 0.03).sin() * 0.1).collect();
        let mut h = Harness::new(options(AudioModulationTarget::PlaybackRate, source), &signal);
        let monitor = h.audio.voice_monitor(h.voice).unwrap();
        let mut output = [0.0; 1200];
        for block in output.chunks_mut(chunk) {
            h.render(block);
        }
        (output, monitor.position_seconds())
    };
    let expected = render(1);
    for chunk in [3, 64, 512, 1200] {
        let actual = render(chunk);
        for (a, b) in actual.0.iter().zip(expected.0) {
            assert!((a - b).abs() < 1e-6);
        }
        assert!((actual.1 - expected.1).abs() < 1e-9);
    }
}

#[test]
fn sidechain_pause_freezes_the_envelope_and_missing_keys_are_silent() {
    let source = AudioModulator::Sidechain {
        key_bus: AudioBusId::from_raw(9),
        attack_seconds: 0.0,
        release_seconds: 0.1,
        floor_db: -20.0,
        ceiling_db: 0.0,
        min: 0.0,
        max: 1.0,
        inverted: false,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    };
    let mut h = Harness::new(options(AudioModulationTarget::Volume, source), &[1.0; 4]);
    h.render(&mut [0.0; 78]);
    h.audio.pause(h.voice).unwrap();
    h.audio.pause(h.key).unwrap();
    h.render(&mut [0.0; 128]);
    h.audio.resume(h.voice).unwrap();
    let mut output = [0.0];
    h.render(&mut output);
    assert!(output[0] > 0.9 && output[0] < 1.0);
    h.audio
        .apply_preset(
            h.voice,
            &AudioPreset {
                modulators: vec![Some(AudioModulator::Sidechain {
                    key_bus: AudioBusId::from_raw(u32::MAX),
                    attack_seconds: 0.0,
                    release_seconds: 0.0,
                    floor_db: -20.0,
                    ceiling_db: 0.0,
                    min: 0.25,
                    max: 0.75,
                    inverted: false,
                    target: AudioModulationTarget::Volume,
                    combination: AudioModulationCombination::Multiply,
                })],
                ..Default::default()
            },
        )
        .unwrap();
    h.render(&mut output);
    assert_eq!(output, [0.25]);
}

#[test]
fn sidechain_level_mapping_validates_ranges_and_roundtrips() {
    let mut state = acacia_audio_voice::voice::modulation::ModulatorState::new(source(false));
    for (input, expected) in [
        (0.0, 0.0),
        (0.1, 0.0),
        (10.0_f32.powf(-0.5), 0.5),
        (1.0, 1.0),
        (2.0, 1.0),
    ] {
        assert!((state.next(1000, input) - expected).abs() < 1e-6);
    }
    let encoded = toml::to_string(&source(true)).unwrap();
    let decoded: AudioModulator = toml::from_str(&encoded).unwrap();
    assert_eq!(decoded, source(true));
    for (floor_db, ceiling_db, attack, release) in [
        (0.0, 0.0, 0.0, 0.0),
        (-121.0, 0.0, 0.0, 0.0),
        (-20.0, 25.0, 0.0, 0.0),
        (f32::NAN, 0.0, 0.0, 0.0),
        (-20.0, 0.0, -1.0, 0.0),
        (-20.0, 0.0, 0.0, f32::INFINITY),
    ] {
        assert!(
            AudioModulator::Sidechain {
                key_bus: AudioBusId::from_raw(9),
                attack_seconds: attack,
                release_seconds: release,
                floor_db,
                ceiling_db,
                min: 0.0,
                max: 1.0,
                inverted: false,
                target: AudioModulationTarget::Volume,
                combination: AudioModulationCombination::Multiply
            }
            .validate()
            .is_err()
        );
    }
}
