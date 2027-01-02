//! Onset taps: the game reads what the installed analyzer published, and a
//! reset reaches the analyzer before its next block.

use super::*;
use crate::fixture::MixerFixture;
use acacia_audio_analysis::AudioAnalyzer;
use acacia_audio_source_graph::MixerHost;

const RATE: u32 = 48_000;
const HOP: usize = 64;

fn controls() -> (AudioMixer<MixerHost>, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings {
        sample_rate: RATE,
        ..Default::default()
    };
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let fixture = MixerFixture::new(sender, &config);
    (AudioMixer::new(fixture.parts(), &config).unwrap(), receiver)
}

fn take_analyzer(receiver: &crossbeam_channel::Receiver<AudioCommand>) -> Option<Box<dyn AudioAnalyzer>> {
    match receiver.try_recv().expect("an analyzer command") {
        AudioCommand::SetBusAnalyzer { bus, slot, analyzer } => {
            assert_eq!((bus, slot), (AudioBusId::MASTER, SLOT));
            analyzer
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn the_game_reads_the_onsets_the_tap_published_and_can_reset_them() {
    let (mut mixer, receiver) = controls();
    let options = AudioOnsetOptions {
        window_size: 256,
        hop_size: HOP,
        ..Default::default()
    };
    mixer.reset_onset(AudioBusId::MASTER).unwrap();
    mixer.start_onset(AudioBusId::MASTER, &options).unwrap();
    assert!(mixer.onset(AudioBusId::MASTER).is_none(), "nothing analyzed yet");
    let mut analyzer = take_analyzer(&receiver).expect("an analyzer to install");
    analyzer.analyze(&[0.0; HOP], 1, RATE, 0);
    let first = mixer.onset(AudioBusId::MASTER).expect("a snapshot after one hop");
    assert_eq!((first.sequence, first.dsp_sample, first.sample_rate), (1, 64, RATE));
    assert!(mixer.onset(AudioBusId::from_raw(9)).is_none());
    mixer.reset_onset(AudioBusId::MASTER).unwrap();
    analyzer.analyze(&[0.0; HOP], 1, RATE, 64);
    let reset = mixer.onset(AudioBusId::MASTER).expect("a snapshot after the reset");
    assert_eq!(
        (reset.sequence, reset.dsp_sample),
        (3, 128),
        "the reset publishes before the next hop"
    );
    assert!(matches!(
        mixer.reset_onset(AudioBusId::from_raw(9)),
        Err(AudioError::InvalidBus(_))
    ));
    mixer.stop_onset(AudioBusId::MASTER).unwrap();
    assert!(take_analyzer(&receiver).is_none());
    assert!(mixer.onset(AudioBusId::MASTER).is_none());
    assert!(receiver.is_empty());
}
