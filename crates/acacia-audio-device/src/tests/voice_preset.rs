use crate::*;
use acacia_audio_clock::AudioEffectInternal as _;
use acacia_audio_clock::AudioSendTap;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::engine::RawId as _;

use acacia_audio_core::{AudioBusId, AudioError, channels::AudioSpeakerLayout, clip::AudioClip};
use acacia_audio_effects::effects::AudioEffectConfig;
use acacia_audio_mixer::{config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_mixer_control::preset::PresetPlayOptions;
use acacia_audio_voice::{
    voice::modulation::AudioLfoWaveform, voice::modulation::AudioModulationCombination,
    voice::modulation::AudioModulationTarget, voice::modulation::AudioModulator, voice::preset::AudioEffectPreset,
    voice::preset::AudioPreset, voice::routing::VoiceSend,
};
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

fn preset(gain: f32) -> AudioPreset {
    AudioPreset {
        modulators: Vec::new(),
        effects: vec![AudioEffectPreset {
            effect: AudioEffectConfig::Gain { gain_db: 0.0 }.into(),
            parameters: vec![(0, gain.into())],
            bypass: false,
        }],
        sends: vec![VoiceSend {
            bus: AudioBusId::MASTER,
            level: 0.5,
            tap: AudioSendTap::PostFader,
        }],
    }
}

fn clip() -> AudioClip {
    AudioClip::buffered(std::sync::Arc::from([1.0; 4]), 1_000, 1, 4, 0.004)
}

#[test]
fn presets_start_modulation_in_the_play_command_and_restart_or_clear_it_atomically() {
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        sample_rate: 1000,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut audio = AudioState::new(tx, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    let modulator = AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Saw,
        frequency_hz: 100.0,
        phase: 0.0,
        min: 0.0,
        max: 1.0,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    };
    let preset = AudioPreset {
        modulators: vec![Some(modulator)],
        ..Default::default()
    };
    let voice = audio
        .play(
            &clip(),
            &PresetPlayOptions {
                options: AudioPlayOptions {
                    looping: true,
                    ..Default::default()
                },
                preset: Some(preset.clone()),
            },
        )
        .unwrap();
    assert_eq!(rx.len(), 1);
    assert_eq!(
        audio
            .modulator_handle(voice, 0)
            .unwrap()
            .map(|handle| audio.modulator(handle).unwrap()),
        Some(modulator)
    );
    let mut output = [0.0; 4];
    for _ in 0..2 {
        let command = rx.recv().unwrap();
        let operations = measure_memory_operations(|| {
            engine.apply_command(command).unwrap();
            engine.render(&mut output, 4, 1, 1000);
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(output, [0.0, 0.1, 0.2, 0.3]);
        audio.apply_preset(voice, &preset).unwrap();
        assert!(audio.apply_preset(voice, &AudioPreset::default()).is_err());
        assert_eq!(
            audio
                .modulator_handle(voice, 0)
                .unwrap()
                .map(|handle| audio.modulator(handle).unwrap()),
            Some(modulator)
        );
    }
    engine.apply_command(rx.recv().unwrap()).unwrap();
    audio.apply_preset(voice, &AudioPreset::default()).unwrap();
    engine.apply_command(rx.recv().unwrap()).unwrap();
    engine.render(&mut output, 4, 1, 1000);
    assert_eq!(output, [1.0; 4]);
    assert_eq!(
        audio
            .modulator_handle(voice, 0)
            .unwrap()
            .map(|handle| audio.modulator(handle).unwrap()),
        None
    );
    for modulators in [
        vec![Some(modulator); 9],
        vec![Some(AudioModulator::Ahdsr {
            attack_seconds: -1.0,
            hold_seconds: 0.0,
            decay_seconds: 0.0,
            sustain: 1.0,
            release_seconds: 0.0,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        })],
    ] {
        let invalid = AudioPreset {
            modulators,
            ..Default::default()
        };
        assert!(audio.apply_preset(voice, &invalid).is_err());
        assert!(
            audio
                .play(
                    &clip(),
                    &PresetPlayOptions {
                        options: AudioPlayOptions::default(),
                        preset: Some(invalid),
                    }
                )
                .is_err()
        );
        assert!(rx.is_empty());
        assert_eq!(
            audio
                .modulator_handle(voice, 0)
                .unwrap()
                .map(|handle| audio.modulator(handle).unwrap()),
            None
        );
    }
}

#[test]
fn playback_presets_are_installed_before_the_first_sample_and_replace_atomically() {
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        sample_rate: 1_000,
        ..Default::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut audio = AudioState::new(tx, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    let voice = audio
        .play(
            &clip(),
            &PresetPlayOptions {
                options: AudioPlayOptions {
                    looping: true,
                    ..Default::default()
                },
                preset: Some(preset(-6.0206)),
            },
        )
        .unwrap();
    let old = audio.effect_handle(voice, 0).unwrap();
    assert_eq!(
        audio
            .effect_param(old, 0)
            .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
        Some(-6.0206)
    );
    let start = rx.recv().unwrap();
    assert!(rx.is_empty(), "a preset starts in one command");
    let mut output = [0.0; 4];
    let operations = measure_memory_operations(|| {
        engine.apply_command(start).unwrap();
        engine.render(&mut output, 4, 1, 1_000);
    });
    assert_eq!(operations, MemoryOperations::default());
    for sample in output {
        assert!((sample - 0.75).abs() < 1e-5);
    }
    audio.apply_preset(voice, &preset(-12.0412)).unwrap();
    assert!(audio.effect(old).is_none());
    let replacement = audio.effect_handle(voice, 0).unwrap();
    assert_ne!(old.generation(), replacement.generation());
    assert!(matches!(
        audio.apply_preset(voice, &AudioPreset::default()),
        Err(AudioError::CommandQueueFull)
    ));
    assert_eq!(
        audio
            .effect_param(replacement, 0)
            .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
        Some(-12.0412)
    );
    let command = rx.recv().unwrap();
    let operations = measure_memory_operations(|| {
        engine.apply_command(command).unwrap();
        engine.render(&mut output, 4, 1, 1_000);
    });
    assert_eq!(operations, MemoryOperations::default());
    for sample in output {
        assert!((sample - 0.375).abs() < 1e-5);
    }
    assert_eq!(engine.drain_reclaims(), 1);
    audio.apply_preset(voice, &AudioPreset::default()).unwrap();
    engine.apply_command(rx.recv().unwrap()).unwrap();
    engine.render(&mut output, 4, 1, 1_000);
    assert_eq!(output, [1.0; 4]);
    assert_eq!(audio.effect_count(voice).unwrap(), 0);
    assert_eq!(
        audio
            .send_level(voice, AudioBusId::MASTER, AudioSendTap::PostFader)
            .unwrap(),
        0.0
    );
}

#[test]
fn rejected_presets_leave_playback_and_effect_handles_untouched() {
    let (tx, rx) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(tx, &AudioMixerSettings::default());
    let voice = audio
        .play(
            &clip(),
            &PresetPlayOptions {
                options: AudioPlayOptions::default(),
                preset: Some(preset(-6.0)),
            },
        )
        .unwrap();
    rx.recv().unwrap();
    let handle = audio.effect_handle(voice, 0).unwrap();
    for invalid in [
        AudioPreset {
            effects: vec![AudioEffectConfig::Gain { gain_db: 0.0 }.into(); 9],
            ..Default::default()
        },
        AudioPreset {
            effects: vec![AudioEffectPreset {
                effect: AudioEffectConfig::Gain { gain_db: 0.0 }.into(),
                parameters: vec![(999, 0.0.into())],
                bypass: false,
            }],
            ..Default::default()
        },
        preset(f32::NAN),
        AudioPreset {
            sends: vec![VoiceSend {
                bus: AudioBusId::from_raw(999),
                level: 1.0,
                tap: AudioSendTap::PreFader,
            }],
            ..Default::default()
        },
    ] {
        assert!(audio.apply_preset(voice, &invalid).is_err());
        assert!(
            audio
                .play(
                    &clip(),
                    &PresetPlayOptions {
                        options: AudioPlayOptions::default(),
                        preset: Some(invalid),
                    }
                )
                .is_err()
        );
        assert_eq!(
            audio
                .effect_param(handle, 0)
                .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
            Some(-6.0)
        );
        assert!(rx.is_empty());
    }
}

#[cfg(feature = "convolution")]
#[path = "voice_preset/loading.rs"]
mod loading;

#[test]
fn serialized_presets_create_independently_controlled_effect_chains() {
    let serialized = serde_json::to_string(&preset(-6.0206)).unwrap();
    let restored: AudioPreset = serde_json::from_str(&serialized).unwrap();
    let config = AudioMixerSettings {
        sample_rate: 1_000,
        mix_layout: Some(AudioSpeakerLayout::mono()),
        ..Default::default()
    };
    let (sender, commands) = crossbeam_channel::bounded(8);
    let mut audio = AudioState::new(sender, &config);
    let mut engine = MixerEngine::new_from_config(&config);
    let options = PresetPlayOptions {
        options: AudioPlayOptions {
            looping: true,
            ..Default::default()
        },
        preset: Some(restored),
    };
    let first = audio.play(&clip(), &options).unwrap();
    let second = audio.play(&clip(), &options).unwrap();
    let first_effect = audio.effect_handle(first, 0).unwrap();
    let second_effect = audio.effect_handle(second, 0).unwrap();
    audio.set_effect_param(first_effect, 0, -12.0412).unwrap();
    assert_eq!(
        audio
            .effect_param(second_effect, 0)
            .and_then(|value| acacia_audio_effects::engine::float_value(&value)),
        Some(-6.0206)
    );
    for command in commands.try_iter() {
        engine.apply_command(command).unwrap();
    }
    let mut output = [0.0; 4];
    engine.render(&mut output, 4, 1, 1_000);
    for sample in output {
        assert!((sample - 1.125).abs() < 1e-5);
    }
}

#[cfg(feature = "convolution")]
#[path = "voice_preset/initial.rs"]
mod initial;
