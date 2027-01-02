//! Snapshot events the event runtime drives: releasing an owner's claim
//! reports the sample its fade-out ends, and only a held claim releases.

use super::*;
use crate::control::internal::AudioMixerInternal;
use crate::fixture::MixerFixture;
use acacia_audio_core::AudioEventId;
use acacia_audio_effects::CurveShape;
use acacia_audio_source_graph::MixerHost;

#[test]
fn releasing_a_snapshot_event_reports_when_its_fade_out_ends() {
    let config = AudioMixerSettings {
        sample_rate: 48_000,
        ..Default::default()
    };
    let (sender, _receiver) = crossbeam_channel::bounded(4);
    let fixture = MixerFixture::new(sender, &config);
    let mut mixer: AudioMixer<MixerHost> = AudioMixer::new(fixture.parts(), &config).unwrap();
    let duck = std::sync::Arc::new(AudioSnapshot {
        name: "duck".into(),
        priority: 1,
        bus_volumes: vec![("Master".into(), 0.5)],
        effect_params: Vec::new(),
        fade_in_seconds: 0.0,
        fade_out_seconds: 0.0,
    });
    let (audible, scheduled) = (AudioEventId::from_raw(1), AudioEventId::from_raw(2));
    mixer
        .acquire_snapshot_event(audible, duck.clone(), 0.into(), 1.0, AudioFade::IMMEDIATE)
        .unwrap();
    mixer
        .acquire_snapshot_event(scheduled, duck, 1_000.into(), 1.0, AudioFade::IMMEDIATE)
        .unwrap();
    let fade = AudioFade {
        seconds: 0.01,
        shape: CurveShape::Linear,
    };
    assert_eq!(
        AudioMixerInternal::release_snapshot_event(&mut mixer, audible, "duck", 100, fade).unwrap(),
        100 + 480
    );
    assert_eq!(
        AudioMixerInternal::release_snapshot_event(&mut mixer, scheduled, "duck", 100, fade).unwrap(),
        100
    );
    assert!(AudioMixerInternal::release_snapshot_event(&mut mixer, audible, "duck", 200, fade).is_err());
    assert!(
        AudioMixerInternal::release_snapshot_event(&mut mixer, AudioEventId::from_raw(3), "duck", 200, fade).is_err()
    );
    assert!(AudioMixerInternal::release_snapshot_event(&mut mixer, audible, "other", 200, fade).is_err());
}
