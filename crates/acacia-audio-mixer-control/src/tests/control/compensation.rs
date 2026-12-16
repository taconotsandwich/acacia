//! Latency compensation: the status reads the meter of the compensation
//! last sent, pending until the render thread reports, and disabled once
//! the budget is zero.

use super::*;
use crate::fixture::MixerFixture;
use acacia_audio_mixer::mixer::compensation::LatencyCompensationState;
use acacia_audio_source_graph::MixerHost;

#[test]
fn status_follows_the_installed_budget_until_compensation_is_disabled() {
    let config = AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(4);
    let fixture = MixerFixture::new(sender, &config);
    let mut mixer: AudioMixer<MixerHost> = AudioMixer::new(fixture.parts(), &config).unwrap();
    assert_eq!(mixer.latency_compensation(), LatencyCompensationStatus::default());
    mixer.set_latency_compensation(256).unwrap();
    assert_eq!(
        mixer.latency_compensation(),
        LatencyCompensationStatus {
            state: LatencyCompensationState::Pending,
            budget_frames: 256,
            required_frames: 0,
        }
    );
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetLatencyCompensation { compensation: Some(_) })
    ));
    mixer.set_latency_compensation(0).unwrap();
    assert_eq!(mixer.latency_compensation(), LatencyCompensationStatus::default());
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetLatencyCompensation { compensation: None })
    ));
    assert!(receiver.is_empty());
}
