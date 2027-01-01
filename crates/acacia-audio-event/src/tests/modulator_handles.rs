use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_core::{AudioClip, AudioError};
use acacia_audio_device::AudioState;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, state::options::AudioPlayOptions};
use acacia_audio_mixer_control::preset::PresetPlayOptions;
use acacia_audio_voice::{
    voice::modulation::AudioModulationCombination, voice::modulation::AudioModulationTarget,
    voice::modulation::AudioModulator, voice::modulation::AudioModulatorOwner, voice::preset::AudioPreset,
};
use std::sync::Arc;

#[path = "modulator_handles/retrigger.rs"]
mod retrigger;

fn definition() -> AudioModulator {
    AudioModulator::Random {
        min: 0.5,
        max: 0.5,
        rate_hz: 0.0,
        seed: 3,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}

fn clip() -> AudioClip {
    AudioClip::buffered(Arc::from([1.0; 128]), 48_000, 1, 128, 128.0 / 48_000.0)
}

#[test]
fn modulator_handles_reject_presets_and_retired_voices() {
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let config = AudioMixerSettings {
        mix_layout: Some(acacia_audio_core::AudioSpeakerLayout::mono()),
        ..Default::default()
    };
    let mut audio = AudioState::new(sender, &config);
    let preset = AudioPreset {
        modulators: vec![Some(definition())],
        ..Default::default()
    };
    let voice = audio
        .play(
            &clip(),
            &PresetPlayOptions {
                options: AudioPlayOptions::default(),
                preset: Some(preset.clone()),
            },
        )
        .unwrap();
    let first = audio.modulator_handle(voice, 0).unwrap().unwrap();
    assert_eq!(
        (first.owner(), first.voice()),
        (AudioModulatorOwner::Voice, Some(voice))
    );
    assert_eq!(first.slot(), 0);
    assert_eq!(audio.modulator(first).unwrap(), definition());
    assert!(
        crate::AudioEvents::new(&audio, 512, 0x6163_6163_6961)
            .unwrap()
            .modulator(first)
            .is_err()
    );
    audio.apply_preset(voice, &preset).unwrap();
    let second = audio.modulator_handle(voice, 0).unwrap().unwrap();
    assert_ne!(first, second);
    assert!(audio.modulator(first).is_err());
    assert!(audio.restart_modulator(first).is_err());
    assert_eq!(audio.modulator(second).unwrap(), definition());
    audio.apply_preset(voice, &AudioPreset::default()).unwrap();
    assert!(audio.modulator(second).is_err());
    assert_eq!(audio.modulator_handle(voice, 0).unwrap(), None);
    audio.apply_preset(voice, &preset).unwrap();
    let final_handle = audio.modulator_handle(voice, 0).unwrap().unwrap();
    let mut mixer = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
    for command in receiver.try_iter() {
        mixer.apply_command(command).unwrap();
    }
    mixer.render(&mut [0.0; 256], 256, 1, 48_000);
    assert!(audio.modulator(final_handle).is_err());
    assert!(audio.restart_modulator(final_handle).is_err());
}

#[test]
fn modulator_handle_survives_failed_queue_admission_and_invalid_presets() {
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let mut audio = AudioState::new(sender, &AudioMixerSettings::default());
    let preset = AudioPreset {
        modulators: vec![Some(definition())],
        ..Default::default()
    };
    let voice = audio
        .play(
            &clip(),
            &PresetPlayOptions {
                options: AudioPlayOptions::default(),
                preset: Some(preset),
            },
        )
        .unwrap();
    let handle = audio.modulator_handle(voice, 0).unwrap().unwrap();
    assert!(matches!(
        audio.apply_preset(voice, &AudioPreset::default()),
        Err(AudioError::CommandQueueFull)
    ));
    let invalid = AudioPreset {
        modulators: vec![Some(AudioModulator::Random {
            min: 2.0,
            max: 1.0,
            rate_hz: 0.0,
            seed: 0,
            target: AudioModulationTarget::Volume,
            combination: AudioModulationCombination::Multiply,
        })],
        ..Default::default()
    };
    assert!(audio.apply_preset(voice, &invalid).is_err());
    assert_eq!(audio.modulator_handle(voice, 0).unwrap(), Some(handle));
    assert_eq!(audio.modulator(handle).unwrap(), definition());
    assert!(matches!(receiver.recv().unwrap(), AudioCommand::PlayVoice { .. }));
    audio.apply_preset(voice, &AudioPreset::default()).unwrap();
    assert!(audio.modulator(handle).is_err());
}

#[test]
fn modulator_handles_do_not_alias_after_runtime_recreation() {
    let make = || {
        let (sender, receiver) = crossbeam_channel::bounded(2);
        let mut audio = AudioState::new(sender, &AudioMixerSettings::default());
        let voice = audio
            .play(
                &clip(),
                &PresetPlayOptions {
                    options: AudioPlayOptions::default(),
                    preset: Some(AudioPreset {
                        modulators: vec![Some(definition())],
                        ..Default::default()
                    }),
                },
            )
            .unwrap();
        let handle = audio.modulator_handle(voice, 0).unwrap().unwrap();
        (audio, receiver, handle)
    };
    let (_, _, stale) = make();
    let (mut audio, _receiver, current) = make();
    assert_eq!(stale.owner(), current.owner());
    assert_ne!(stale, current);
    assert!(audio.modulator(stale).is_err());
    assert!(audio.restart_modulator(stale).is_err());
    assert_eq!(audio.modulator(current).unwrap(), definition());
}
