//! Bus modulators: a send modulator targets another bus, and removing a
//! modulator empties its slot and retires its handle.

use super::*;
use crate::fixture::MixerFixture;
use acacia_audio_clock::AudioSendTap;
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
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let fixture = MixerFixture::new(sender, &config);
    let mixer = AudioMixer::new(fixture.parts(), &config).unwrap();
    Controls {
        music: mixer.find_bus("Music").unwrap(),
        reverb: mixer.find_bus("Reverb").unwrap(),
        mixer,
        receiver,
    }
}

fn lfo() -> AudioModulator {
    AudioModulator::Lfo {
        waveform: AudioLfoWaveform::Sine,
        frequency_hz: 2.0,
        phase: 0.0,
        min: 0.5,
        max: 1.0,
        target: AudioModulationTarget::Volume,
        combination: AudioModulationCombination::Multiply,
    }
}

#[test]
fn a_send_modulator_must_target_another_bus() {
    let Controls {
        mut mixer,
        receiver,
        music,
        reverb,
    } = controls();
    assert!(matches!(
        mixer.set_modulator(
            music,
            0,
            Some(lfo().with_target(AudioModulationTarget::SendLevel {
                bus: music,
                tap: AudioSendTap::PostFader
            }))
        ),
        Err(AudioError::InvalidParameter {
            name: "bus modulator",
            reason: "send destination must differ from its source",
        })
    ));
    assert!(mixer.modulator_handle(music, 0).unwrap().is_none());
    assert!(receiver.is_empty());
    let handle = mixer
        .set_modulator(
            music,
            0,
            Some(lfo().with_target(AudioModulationTarget::SendLevel {
                bus: reverb,
                tap: AudioSendTap::PostFader,
            })),
        )
        .unwrap()
        .unwrap();
    assert_eq!(
        mixer.modulator(handle).unwrap().target(),
        AudioModulationTarget::SendLevel {
            bus: reverb,
            tap: AudioSendTap::PostFader
        }
    );
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetBusModulator { bus, slot: 0, modulator: Some(_) }) if bus == music
    ));
    assert!(receiver.is_empty());
}

#[test]
fn removing_a_modulator_empties_its_slot_and_retires_its_handle() {
    let Controls {
        mut mixer,
        receiver,
        music,
        ..
    } = controls();
    let handle = mixer.set_modulator(music, 2, Some(lfo())).unwrap().unwrap();
    assert_eq!(mixer.modulator_handle(music, 2).unwrap(), Some(handle));
    receiver.try_recv().unwrap();
    assert!(mixer.set_modulator(music, 2, None).unwrap().is_none());
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetBusModulator { bus, slot: 2, modulator: None }) if bus == music
    ));
    assert!(mixer.modulator_handle(music, 2).unwrap().is_none());
    assert!(mixer.modulator(handle).is_err());
    assert!(receiver.is_empty());
}
