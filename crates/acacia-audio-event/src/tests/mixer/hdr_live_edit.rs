use acacia_audio_core::AudioBusId;
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings, schema::hdr::AudioHdrConfig};
use acacia_audio_mixer_control::control::internal::AudioMixerInternal as _;

const MUSIC: AudioBusId = AudioBusId::MUSIC;

#[test]
fn hdr_live_edit_carries_the_window_on_the_wire() {
    let edit: crate::live_update::AudioLiveEdit = serde_json::from_value(serde_json::json!({
        "operation": "mix",
        "edit": {
            "operation": "bus_hdr",
            "bus": 1,
            "config": { "threshold_db": -6.0, "ratio": 2.0 },
        },
    }))
    .unwrap();
    let mut mix = Mix::new();
    let mut mixer = AudioMixer::new(mix.audio.mixer_parts(), &AudioMixerSettings::default()).unwrap();
    while mix.receiver.try_recv().is_ok() {}
    let result = edit.apply(&mut crate::live_update::AudioLiveContext {
        audio: &mut mix.audio,
        mixer: &mut mixer,
        events: None,
        beat: None,
        input: None,
        processors: None,
        capture: None,
    });
    assert!(matches!(result, Ok(crate::live_update::AudioLiveEditResult::Accepted)));
    let Ok(AudioCommand::Mix(acacia_audio_mixer::command::MixCommand::SetBusHdr { bus, config })) =
        mix.receiver.try_recv()
    else {
        panic!("the edit did not reach the mixer");
    };
    assert_eq!(bus, MUSIC);
    assert_eq!(
        config,
        Some(AudioHdrConfig {
            threshold_db: -6.0,
            ratio: 2.0,
            ..AudioHdrConfig::default()
        })
    );
}

struct Mix {
    audio: AudioState,
    receiver: crossbeam_channel::Receiver<AudioCommand>,
}

impl Mix {
    fn new() -> Self {
        let config = AudioMixerSettings {
            buffer_size: 1024,
            ..Default::default()
        };
        let (sender, receiver) = crossbeam_channel::bounded(64);
        let audio = AudioState::new(sender, &config);
        Self { audio, receiver }
    }
}
