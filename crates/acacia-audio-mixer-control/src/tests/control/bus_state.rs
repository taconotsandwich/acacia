//! Bus mute, solo and pause: each setter sends its command, then mirrors
//! it, and a refused send leaves the mirror as it was.

use super::*;
use crate::fixture::MixerFixture;
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_source_graph::MixerHost;

fn controls(
    capacity: usize,
) -> (
    AudioMixer<MixerHost>,
    crossbeam_channel::Receiver<AudioCommand>,
    AudioBusId,
) {
    let config = AudioMixerSettings {
        buses: vec![AudioBusConfig {
            name: "Music".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(capacity);
    let fixture = MixerFixture::new(sender, &config);
    let mixer = AudioMixer::new(fixture.parts(), &config).unwrap();
    let music = mixer.find_bus("Music").unwrap();
    (mixer, receiver, music)
}

#[test]
fn bus_mute_solo_and_pause_are_sent_then_mirrored() {
    let (mut mixer, receiver, music) = controls(8);
    mixer.set_bus_muted(music, true).unwrap();
    mixer.set_bus_soloed(music, true).unwrap();
    mixer.set_bus_paused(music, true).unwrap();
    let bus = mixer.bus(music).unwrap();
    assert!(bus.muted && bus.soloed && bus.paused);
    assert!(!mixer.bus(AudioBusId(0)).unwrap().paused);
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetBusMute { bus_id, muted: true }) if bus_id == music
    ));
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetBusSolo { bus_id, soloed: true }) if bus_id == music
    ));
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetBusPause { bus_id, paused: true }) if bus_id == music
    ));
    mixer.set_bus_paused(music, false).unwrap();
    assert!(!mixer.bus(music).unwrap().paused);
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetBusPause { bus_id, paused: false }) if bus_id == music
    ));
    assert!(receiver.is_empty());
}

#[test]
fn bus_state_setters_refuse_unknown_buses_and_full_queues_without_mirroring() {
    let (mut mixer, receiver, music) = controls(1);
    let unknown = AudioBusId(99);
    assert!(matches!(
        mixer.set_bus_muted(unknown, true),
        Err(AudioError::InvalidBus(_))
    ));
    assert!(matches!(
        mixer.set_bus_soloed(unknown, true),
        Err(AudioError::InvalidBus(_))
    ));
    assert!(matches!(
        mixer.set_bus_paused(unknown, true),
        Err(AudioError::InvalidBus(_))
    ));
    assert!(receiver.is_empty());
    mixer.set_bus_muted(AudioBusId(0), true).unwrap();
    assert!(matches!(
        mixer.set_bus_paused(music, true),
        Err(AudioError::CommandQueueFull)
    ));
    assert!(matches!(
        mixer.set_bus_soloed(music, true),
        Err(AudioError::CommandQueueFull)
    ));
    let bus = mixer.bus(music).unwrap();
    assert!(!bus.paused && !bus.soloed);
    assert_eq!(receiver.len(), 1);
}
