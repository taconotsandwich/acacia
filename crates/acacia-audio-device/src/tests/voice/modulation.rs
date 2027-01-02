use crate::AudioState;
use acacia_audio_core::AudioClip;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_voice::voice::modulation::ModulatorState;
use acacia_audio_voice::{
    voice::modulation::AudioLfoWaveform, voice::modulation::AudioModulationCombination,
    voice::modulation::AudioModulationTarget, voice::modulation::AudioModulator,
};
use std::sync::Arc;

#[path = "effect_modulation.rs"]
mod effects;
#[path = "playback_rate_modulation.rs"]
mod playback_rate;
#[path = "send_modulation.rs"]
mod sends;
#[path = "sidechain_modulation.rs"]
mod sidechain;

#[test]
fn pause_freezes_envelopes_and_key_off_releases_them_after_resume() {
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(sender, &config);
    let mut mixer = MixerEngine::new_from_config(&config);
    let clip = AudioClip::buffered(Arc::from([1.0; 1024]), 48_000, 1, 1024, 1024.0 / 48_000.0);
    let voice = audio
        .play(
            &clip,
            &acacia_audio_mixer_control::preset::PresetPlayOptions {
                options: AudioPlayOptions::default(),
                preset: Some(acacia_audio_voice::voice::preset::AudioPreset {
                    modulators: vec![Some(AudioModulator::Ahdsr {
                        attack_seconds: 0.001,
                        hold_seconds: 0.0,
                        decay_seconds: 0.0,
                        sustain: 1.0,
                        release_seconds: 0.001,
                        target: AudioModulationTarget::Volume,
                        combination: AudioModulationCombination::Multiply,
                    })],
                    ..Default::default()
                }),
            },
        )
        .unwrap();
    for command in receiver.try_iter() {
        mixer.apply_command(command).unwrap();
    }
    let mut output = [0.0; 24];
    mixer.render(&mut output, 24, 1, 48_000);
    assert!((output[23] - 23.0 / 48.0).abs() < 1e-6);
    mixer
        .apply_command(AudioCommand::PauseVoice { voice_id: voice })
        .unwrap();
    mixer.render(&mut output, 24, 1, 48_000);
    assert_eq!(output, [0.0; 24]);
    mixer
        .apply_command(AudioCommand::ResumeVoice { voice_id: voice })
        .unwrap();
    mixer.render(&mut output, 24, 1, 48_000);
    assert!((output[0] - 0.5).abs() < 1e-6);
    mixer
        .apply_command(AudioCommand::SetBusPause {
            bus_id: acacia_audio_core::AudioBusId::MASTER,
            paused: true,
        })
        .unwrap();
    mixer
        .apply_command(AudioCommand::KeyOffVoice { voice_id: voice })
        .unwrap();
    mixer.render(&mut output, 24, 1, 48_000);
    assert_eq!(output, [0.0; 24]);
    mixer
        .apply_command(AudioCommand::SetBusPause {
            bus_id: acacia_audio_core::AudioBusId::MASTER,
            paused: false,
        })
        .unwrap();
    mixer.render(&mut output, 24, 1, 48_000);
    assert!((output[0] - 1.0).abs() < 1e-6);
    assert!((output[23] - 25.0 / 48.0).abs() < 1e-6);
    mixer.render(&mut output, 24, 1, 48_000);
    mixer.render(&mut output, 24, 1, 48_000);
    assert!(output.iter().all(|value| value.abs() < 1e-6));
}

#[test]
fn lfo_and_envelope_have_sample_rate_shapes_and_release_from_current_level() {
    let mut lfo = ModulatorState::new(AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Sine,
        frequency_hz: 1.0,
        phase: 0.0,
        min: 0.0,
        max: 1.0,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    });
    for value in [0.0, 0.5, 1.0, 0.5, 0.0] {
        assert!((lfo.next(4, 0.0) - value).abs() < 1e-6);
    }
    let envelope = AudioModulator::Ahdsr {
        attack_seconds: 0.25,
        hold_seconds: 0.25,
        decay_seconds: 0.25,
        sustain: 0.5,
        release_seconds: 0.25,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    };
    let mut state = ModulatorState::new(envelope);
    for value in [0.0, 0.5, 1.0, 1.0, 1.0, 0.75, 0.5] {
        assert_eq!(state.next(8, 0.0), value);
    }
    state.key_off();
    for value in [0.5, 0.25, 0.0, 0.0] {
        assert_eq!(state.next(8, 0.0), value);
    }
    let mut early = ModulatorState::new(envelope);
    assert_eq!(early.next(8, 0.0), 0.0);
    early.key_off();
    assert_eq!(early.next(8, 0.0), 0.5);
    early.key_off();
    assert_eq!(early.next(8, 0.0), 0.25);
    assert_eq!(early.next(8, 0.0), 0.0);
}

#[test]
fn seeded_random_values_change_only_at_their_sample_hold_boundaries() {
    let definition = AudioModulator::Random {
        min: 0.2,
        max: 0.8,
        rate_hz: 2.0,
        seed: 42,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    };
    let mut state = ModulatorState::new(definition);
    let values: Vec<_> = (0..12).map(|_| state.next(8, 0.0)).collect();
    assert!(values.iter().all(|value| (0.2..=0.8).contains(value)));
    for group in values.as_chunks::<4>().0 {
        assert!(group.iter().all(|value| *value == group[0]));
    }
    assert_ne!(values[0], values[4]);
    let mut replay = ModulatorState::new(definition);
    assert_eq!(values, (0..12).map(|_| replay.next(8, 0.0)).collect::<Vec<_>>());
    let mut fixed = ModulatorState::new(AudioModulator::Random {
        min: 0.2,
        max: 0.8,
        rate_hz: 0.0,
        seed: 42,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    });
    assert!((0..100).all(|_| fixed.next(8, 0.0) == values[0]));
}

#[test]
fn random_hold_periods_land_on_integer_output_samples() {
    for frequency in [1.0, 7.0, 100.0, 800.0, 1000.0] {
        let mut state = ModulatorState::new(AudioModulator::Random {
            min: 0.0,
            max: 1.0,
            rate_hz: frequency,
            seed: 17,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        });
        let mut previous = state.next(48_000, 0.0);
        let mut previous_period = 0;
        for frame in 1..96_000 {
            let period = (frame as f64 * f64::from(frequency) / 48_000.0).floor() as u32;
            let value = state.next(48_000, 0.0);
            assert_eq!(
                value != previous,
                period != previous_period,
                "frequency {frequency}, frame {frame}"
            );
            previous = value;
            previous_period = period;
        }
    }
}

fn rendered(chunk: usize) -> Vec<f32> {
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(sender, &config);
    let mut mixer = MixerEngine::new_from_config(&config);
    let clip = AudioClip::buffered(Arc::from([1.0; 2048]), 48_000, 1, 2048, 2048.0 / 48_000.0);
    let _voice = audio
        .play(
            &clip,
            &acacia_audio_mixer_control::preset::PresetPlayOptions {
                options: AudioPlayOptions {
                    start_at: Some((17).into()),
                    ..Default::default()
                },
                preset: Some(acacia_audio_voice::voice::preset::AudioPreset {
                    modulators: vec![
                        Some(AudioModulator::Lfo {
                            waveform: AudioLfoWaveform::Triangle,
                            frequency_hz: 137.0,
                            phase: 0.0,
                            min: 0.2,
                            max: 0.8,
                            target: AudioModulationTarget::Volume,
                            combination: AudioModulationCombination::Multiply,
                        }),
                        Some(AudioModulator::Random {
                            min: 0.5,
                            max: 1.0,
                            rate_hz: 800.0,
                            seed: 19,
                            target: AudioModulationTarget::Volume,
                            combination: AudioModulationCombination::Multiply,
                        }),
                    ],
                    ..Default::default()
                }),
            },
        )
        .unwrap();
    for command in receiver.try_iter() {
        mixer.apply_command(command).unwrap();
    }
    let mut output = vec![0.0; 1200];
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        for block in output.chunks_mut(chunk) {
            mixer.render(block, block.len(), 1, 48_000);
            mixer.advance_clock(block.len() as u64);
        }
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(output[..17].iter().all(|value| *value == 0.0));
    assert!(output[17..].iter().all(|value| (0.1..=0.8).contains(value)));
    output
}

#[test]
fn scheduled_modulation_is_identical_across_callback_sizes_without_allocating() {
    let expected = rendered(1);
    for chunk in [3, 32, 128, 512, 1200] {
        assert_eq!(rendered(chunk), expected);
    }
}

#[test]
fn failed_modulator_edit_preserves_game_side_state_and_invalid_commands_are_ignored() {
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        ..Default::default()
    };
    let mut audio = AudioState::new(sender, &config);
    let clip = AudioClip::buffered(Arc::from([1.0; 128]), 48_000, 1, 128, 128.0 / 48_000.0);
    let voice = audio.play(&clip, &AudioPlayOptions::default()).unwrap();
    let definition = AudioModulator::Random {
        min: 0.5,
        max: 0.5,
        rate_hz: 0.0,
        seed: 0,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    };
    let preset = acacia_audio_voice::voice::preset::AudioPreset {
        modulators: vec![Some(definition)],
        ..Default::default()
    };
    assert!(audio.apply_preset(voice, &preset).is_err());
    assert_eq!(
        audio
            .modulator_handle(voice, 0)
            .unwrap()
            .map(|handle| audio.modulator(handle).unwrap()),
        None
    );
    let mut mixer = MixerEngine::new_from_config(&config);
    mixer.apply_command(receiver.recv().unwrap()).unwrap();
    audio.apply_preset(voice, &preset).unwrap();
    mixer.apply_command(receiver.recv().unwrap()).unwrap();
    assert_eq!(
        audio
            .modulator_handle(voice, 0)
            .unwrap()
            .map(|handle| audio.modulator(handle).unwrap()),
        Some(definition)
    );
    assert!(
        audio
            .apply_preset(
                voice,
                &acacia_audio_voice::voice::preset::AudioPreset {
                    modulators: vec![None; 9],
                    ..Default::default()
                },
            )
            .is_err()
    );
    mixer
        .apply_command(AudioCommand::SetVoiceModulator {
            initial_control: None,
            prepared: None,
            voice_id: voice,
            slot: usize::MAX,
            modulator: Some(definition),
        })
        .unwrap();
    let mut output = [0.0; 8];
    mixer.render(&mut output, 8, 1, 48_000);
    assert_eq!(output, [0.5; 8]);
}
