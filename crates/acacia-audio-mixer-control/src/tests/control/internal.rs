//! The bus structure edits engine crates make through `AudioMixerInternal`
//! reach the mixer: effects, presets, sends, sidechains, modulators and
//! snapshot registration.

use super::*;
use crate::fixture::MixerFixture;
use crate::test_effect::TypedEffect;
use acacia_audio_effects::effects::AudioEffectKind;
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_source_graph::MixerHost;
use acacia_audio_voice::voice::modulation::{
    AudioLfoWaveform, AudioModulationCombination, AudioModulationTarget, AudioModulator,
};

struct Controls {
    mixer: AudioMixer<MixerHost>,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
    music: AudioBusId,
    reverb: AudioBusId,
}

fn controls() -> Controls {
    let config = AudioMixerSettings {
        buses: ["Music", "Reverb"]
            .into_iter()
            .map(|name| AudioBusConfig {
                name: name.into(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(16);
    let fixture = MixerFixture::new(sender, &config);
    let mixer = AudioMixer::new(fixture.parts(), &config).unwrap();
    Controls {
        music: mixer.find_bus("Music").unwrap(),
        reverb: mixer.find_bus("Reverb").unwrap(),
        mixer,
        receiver,
    }
}

const GAIN: AudioEffectConfig = AudioEffectConfig::Gain { gain_db: -6.0 };

#[test]
fn effect_edits_install_and_clear_bus_slots() {
    let Controls {
        mut mixer,
        receiver: _receiver,
        music,
        ..
    } = controls();
    AudioMixerInternal::set_effect(&mut mixer, music, 2, Some(&GAIN)).unwrap();
    assert!(mixer.effect_handle(music, 2).is_some());
    AudioMixerInternal::set_effect(&mut mixer, music, 2, None).unwrap();
    assert!(mixer.effect_handle(music, 2).is_none());

    let gain = AudioMixerInternal::add_effect(&mut mixer, music, &GAIN).unwrap();
    assert_eq!(mixer.effect_kind(gain), Some(AudioEffectKind::Gain));
    let custom =
        AudioMixerInternal::add_custom_effect(&mut mixer, music, |_, _, _| Box::new(TypedEffect::new())).unwrap();
    assert_eq!(mixer.effect_kind(custom), Some(AudioEffectKind::Custom));
    assert_eq!(mixer.effect_count(music).unwrap(), 2);
}

#[test]
fn a_preset_replaces_the_bus_chain() {
    let Controls {
        mut mixer,
        receiver: _receiver,
        music,
        ..
    } = controls();
    let preset = AudioPreset {
        effects: vec![GAIN.into()],
        ..Default::default()
    };
    AudioMixerInternal::apply_preset(&mut mixer, music, &preset).unwrap();
    let installed = mixer.effect_handle(music, 0).unwrap();
    assert_eq!(mixer.effect_kind(installed), Some(AudioEffectKind::Gain));
}

#[test]
fn sends_and_sidechains_change_the_routing() {
    let Controls {
        mut mixer,
        receiver,
        music,
        reverb,
    } = controls();
    AudioMixerInternal::set_send(&mut mixer, music, reverb, 0.5, AudioSendTap::PostFader).unwrap();
    assert_eq!(mixer.send_level(music, reverb, AudioSendTap::PostFader), Some(0.5));
    AudioMixerInternal::remove_send(&mut mixer, music, reverb, AudioSendTap::PostFader).unwrap();
    assert_eq!(mixer.send_level(music, reverb, AudioSendTap::PostFader), None);
    let _ = receiver.try_iter().count();

    AudioMixerInternal::set_sidechain(&mut mixer, music, reverb, Sidechain::default()).unwrap();
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetBusSidechain { bus, sidechain: Some(duck) }) if bus == music && duck.key_bus == reverb
    ));
    AudioMixerInternal::clear_sidechain(&mut mixer, music).unwrap();
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetBusSidechain { bus, sidechain: None }) if bus == music
    ));
}

#[test]
fn a_modulator_and_a_snapshot_are_installed() {
    let Controls {
        mut mixer,
        receiver: _receiver,
        music,
        ..
    } = controls();
    let lfo = AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Sine,
        frequency_hz: 2.0,
        phase: 0.0,
        min: 0.5,
        max: 1.0,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    };
    let handle = AudioMixerInternal::set_modulator(&mut mixer, music, 1, Some(lfo))
        .unwrap()
        .unwrap();
    assert_eq!(mixer.modulator_handle(music, 1).unwrap(), Some(handle));

    let duck = AudioSnapshot {
        name: "duck".into(),
        priority: 1,
        bus_volumes: vec![("Master".into(), 0.5)],
        effect_params: Vec::new(),
        fade_in_seconds: 0.0,
        fade_out_seconds: 0.0,
    };
    AudioMixerInternal::register_snapshot(&mut mixer, &duck).unwrap();
    assert_eq!(mixer.snapshot("duck").map(|snapshot| snapshot.priority), Some(1));
}
