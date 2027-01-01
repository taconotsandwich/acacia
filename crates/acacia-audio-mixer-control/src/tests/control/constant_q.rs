//! Constant-Q taps: a bus reports a running tap from its start until its
//! stop, and a bus without one reports none.

use super::*;
use crate::fixture::MixerFixture;
use acacia_audio_source_graph::MixerHost;

fn controls() -> (AudioMixer<MixerHost>, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings::default();
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let fixture = MixerFixture::new(sender, &config);
    (AudioMixer::new(fixture.parts(), &config).unwrap(), receiver)
}

#[test]
fn a_constant_q_tap_runs_from_its_start_until_its_stop() {
    let (mut mixer, receiver) = controls();
    let options = AudioConstantQOptions {
        min_hz: 440.0,
        bands: 12,
        ..Default::default()
    };
    assert!(!mixer.constant_q_running(AudioBusId::MASTER));
    assert!(!mixer.constant_q_running(AudioBusId::from_raw(9)));
    mixer.start_constant_q(AudioBusId::MASTER, &options).unwrap();
    assert!(mixer.constant_q_running(AudioBusId::MASTER));
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetBusAnalyzer {
            bus: AudioBusId::MASTER,
            slot: SLOT,
            analyzer: Some(_)
        })
    ));
    mixer.stop_constant_q(AudioBusId::MASTER).unwrap();
    assert!(!mixer.constant_q_running(AudioBusId::MASTER));
    assert!(matches!(
        receiver.try_recv(),
        Ok(AudioCommand::SetBusAnalyzer {
            bus: AudioBusId::MASTER,
            slot: SLOT,
            analyzer: None
        })
    ));
    assert!(receiver.is_empty());
}
