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
    assert_eq!(mixer.bus_muted(music), Some(false));
    assert_eq!(mixer.bus_soloed(music), Some(false));
    assert_eq!(mixer.bus_paused(music), Some(false));
    assert_eq!(mixer.bus_muted(AudioBusId::from_raw(99)), None);
    assert_eq!(mixer.bus_soloed(AudioBusId::from_raw(99)), None);
    assert_eq!(mixer.bus_paused(AudioBusId::from_raw(99)), None);
    mixer.set_bus_muted(music, true).unwrap();
    mixer.set_bus_soloed(music, true).unwrap();
    mixer.set_bus_paused(music, true).unwrap();
    let bus = mixer.bus(music).unwrap();
    assert!(bus.muted && bus.soloed && bus.paused);
    assert_eq!(mixer.bus_muted(music), Some(true));
    assert_eq!(mixer.bus_soloed(music), Some(true));
    assert_eq!(mixer.bus_paused(music), Some(true));
    assert_eq!(mixer.bus_paused(AudioBusId::MASTER), Some(false));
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
    assert_eq!(mixer.bus_paused(music), Some(false));
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetBusPause { bus_id, paused: false }) if bus_id == music
    ));
    assert!(receiver.is_empty());
}

#[test]
fn default_bus_id_constants_match_default_mixer_and_csharp() {
    let config = AudioMixerSettings::default();
    let (sender, _receiver) = crossbeam_channel::bounded(8);
    let fixture = MixerFixture::new(sender, &config);
    let mixer = AudioMixer::new(fixture.parts(), &config).unwrap();
    let expected = [
        ("Master", "Master", AudioBusId::MASTER, 0u32),
        ("Music", "Music", AudioBusId::MUSIC, 1u32),
        ("SFX", "Sfx", AudioBusId::SFX, 2u32),
        ("Voice", "Voice", AudioBusId::VOICE, 3u32),
        ("UI", "UI", AudioBusId::UI, 4u32),
    ];
    let csharp = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dotnet/Acacia/Engine/Audio/AudioBusId.cs"),
    )
    .expect("read C# AudioBusId.cs");
    for (bus_path, csharp_name, constant, raw) in expected {
        assert_eq!(constant, AudioBusId::from_raw(raw));
        assert_eq!(mixer.find_bus(bus_path), Some(constant));
        let needle = format!("public static AudioBusId {csharp_name} => new({raw});");
        assert!(csharp.contains(&needle), "C# AudioBusId.cs is missing `{needle}`");
    }
}

#[test]
fn bus_state_setters_refuse_unknown_buses_and_full_queues_without_mirroring() {
    let (mut mixer, receiver, music) = controls(1);
    let unknown = AudioBusId::from_raw(99);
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
    mixer.set_bus_muted(AudioBusId::MASTER, true).unwrap();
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
