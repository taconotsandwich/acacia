use acacia_audio_core::{AudioClip, AudioError};
use acacia_audio_device::AudioState;
use acacia_audio_mixer::{command::AudioCommand, config::AudioConfig, state::options::PlayOptions};
use acacia_audio_voice::{
    voice::modulation::Modulator, voice::modulation::ModulatorOwner,
    voice::modulation::ModulatorSource, voice::preset::AudioPreset,
};
use std::sync::Arc;

#[path = "modulator_handles/retrigger.rs"]
mod retrigger;

fn definition() -> Modulator {
    Modulator::volume(ModulatorSource::Random {
        min: 0.5,
        max: 0.5,
        rate_hz: 0.0,
        seed: 3,
    })
}

fn clip() -> AudioClip {
    AudioClip::buffered(Arc::from([1.0; 128]), 48_000, 1, 128, 128.0 / 48_000.0)
}

#[test]
fn modulator_handles_reject_replacements_presets_and_retired_voices() {
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let config = AudioConfig {
        mix_layout: Some(acacia_audio_core::SpeakerLayout::mono()),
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
            &PlayOptions {
                preset: Some(preset.clone()),
                ..Default::default()
            },
        )
        .unwrap();
    let first = audio.modulator_handle(voice, 0).unwrap().unwrap();
    assert_eq!(first.owner(), ModulatorOwner::Voice(voice));
    assert_eq!(first.slot(), 0);
    assert_eq!(audio.modulator(first).unwrap(), definition());
    assert!(
        crate::AudioEvents::new(&audio, 512, 0x6163_6163_6961)
            .unwrap()
            .modulator(first)
            .is_err()
    );
    let second = audio
        .set_modulator(voice, 0, Some(definition()))
        .unwrap()
        .unwrap();
    assert_ne!(first, second);
    assert!(audio.modulator(first).is_err());
    assert!(audio.remove_modulator(first).is_err());
    assert_eq!(audio.modulator(second).unwrap(), definition());
    audio.apply_preset(voice, &preset).unwrap();
    let third = audio.modulator_handle(voice, 0).unwrap().unwrap();
    assert_ne!(second, third);
    assert!(audio.remove_modulator(second).is_err());
    audio.remove_modulator(third).unwrap();
    assert!(audio.modulator(third).is_err());
    assert_eq!(audio.modulator_handle(voice, 0).unwrap(), None);
    let final_handle = audio
        .set_modulator(voice, 0, Some(definition()))
        .unwrap()
        .unwrap();
    let mut mixer = acacia_audio_mixer::mixer::state::MixerEngine::new_from_config(&config);
    for command in receiver.try_iter() {
        mixer.apply_command(command).unwrap();
    }
    mixer.render(&mut [0.0; 256], 256, 1, 48_000);
    assert!(audio.modulator(final_handle).is_err());
    assert!(audio.remove_modulator(final_handle).is_err());
}

#[test]
fn modulator_handle_survives_failed_queue_admission_and_invalid_edits() {
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let mut audio = AudioState::new(sender, &AudioConfig::default());
    let voice = audio.play(&clip(), &PlayOptions::default()).unwrap();
    receiver.recv().unwrap();
    let handle = audio
        .set_modulator(voice, 0, Some(definition()))
        .unwrap()
        .unwrap();
    assert!(matches!(
        audio.set_modulator(voice, 0, Some(definition())),
        Err(AudioError::CommandQueueFull)
    ));
    assert!(matches!(
        audio.remove_modulator(handle),
        Err(AudioError::CommandQueueFull)
    ));
    assert!(matches!(
        audio.apply_preset(voice, &AudioPreset::default()),
        Err(AudioError::CommandQueueFull)
    ));
    let invalid = Modulator::volume(ModulatorSource::Random {
        min: 2.0,
        max: 1.0,
        rate_hz: 0.0,
        seed: 0,
    });
    assert!(audio.set_modulator(voice, 0, Some(invalid)).is_err());
    assert_eq!(audio.modulator_handle(voice, 0).unwrap(), Some(handle));
    assert_eq!(audio.modulator(handle).unwrap(), definition());
    assert!(matches!(
        receiver.recv().unwrap(),
        AudioCommand::SetVoiceModulator {
            modulator: Some(_),
            ..
        }
    ));
    audio.remove_modulator(handle).unwrap();
    assert!(audio.modulator(handle).is_err());
}

#[test]
fn modulator_handles_do_not_alias_after_runtime_recreation() {
    let make = || {
        let (sender, receiver) = crossbeam_channel::bounded(2);
        let mut audio = AudioState::new(sender, &AudioConfig::default());
        let voice = audio.play(&clip(), &PlayOptions::default()).unwrap();
        let handle = audio
            .set_modulator(voice, 0, Some(definition()))
            .unwrap()
            .unwrap();
        (audio, receiver, handle)
    };
    let (_, _, stale) = make();
    let (mut audio, _receiver, current) = make();
    assert_eq!(stale.owner(), current.owner());
    assert_ne!(stale, current);
    assert!(audio.modulator(stale).is_err());
    assert!(audio.remove_modulator(stale).is_err());
    assert_eq!(audio.modulator(current).unwrap(), definition());
}
