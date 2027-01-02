//! Bus sends: a send that would close a routing cycle is refused before
//! anything is sent, and the engine-facing lookup reports a live send's
//! level and tap.

use super::*;
use crate::control::internal::AudioMixerInternal;
use crate::fixture::MixerFixture;
use acacia_audio_mixer::config::AudioBusConfig;
use acacia_audio_source_graph::MixerHost;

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

#[test]
fn a_send_is_installed_unless_it_closes_a_routing_cycle() {
    let Controls {
        mut mixer,
        receiver,
        music,
        reverb,
    } = controls();
    mixer.set_send(music, reverb, 0.5, AudioSendTap::PostFader).unwrap();
    assert_eq!(mixer.send_level(music, reverb, AudioSendTap::PostFader), Some(0.5));
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetBusSend { source, target, level, tap: AudioSendTap::PostFader })
            if source == music && target == reverb && level == 0.5
    ));
    assert!(matches!(
        mixer.set_send(reverb, music, 0.5, AudioSendTap::PostFader),
        Err(AudioError::InvalidParameter { name: "send", .. })
    ));
    assert_eq!(mixer.send_level(reverb, music, AudioSendTap::PostFader), None);
    assert!(receiver.is_empty());
}

#[test]
fn engine_send_lookup_reports_the_level_and_tap_of_a_live_send() {
    let Controls {
        mut mixer,
        receiver,
        music,
        reverb,
    } = controls();
    assert_eq!(mixer.get_send(music, reverb), None);
    mixer.set_send(music, reverb, 0.25, AudioSendTap::PreFader).unwrap();
    assert_eq!(
        AudioMixerInternal::get_send(&mixer, music, reverb),
        Some((0.25, AudioSendTap::PreFader))
    );
    assert_eq!(AudioMixerInternal::get_send(&mixer, reverb, music), None);
    assert_eq!(
        AudioMixerInternal::get_send(&mixer, music, AudioBusId::from_raw(99)),
        None
    );
    mixer.remove_send(music, reverb, AudioSendTap::PreFader).unwrap();
    assert_eq!(AudioMixerInternal::get_send(&mixer, music, reverb), None);
    assert_eq!(receiver.len(), 2);
}
