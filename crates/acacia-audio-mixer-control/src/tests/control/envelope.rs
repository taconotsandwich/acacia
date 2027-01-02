//! Envelope taps: the game reads what the installed analyzer published,
//! and a reset reaches the analyzer before its next block.

use super::*;
use crate::fixture::MixerFixture;
use acacia_audio_analysis::AudioAnalyzer;
use acacia_audio_source_graph::MixerHost;

const RATE: u32 = 48_000;

fn controls() -> (AudioMixer<MixerHost>, crossbeam_channel::Receiver<AudioCommand>) {
    let config = AudioMixerSettings::default().with_sample_rate(RATE);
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
fn the_game_reads_the_envelope_the_tap_published_and_can_reset_it() {
    let (mut mixer, receiver) = controls();
    let options = AudioEnvelopeOptions::default()
        .with_attack_ms(0.0)
        .with_release_ms(1000.0)
        .with_hop_size(4);
    mixer.start_envelope(AudioBusId::MASTER, &options).unwrap();
    assert!(mixer.envelope_running(AudioBusId::MASTER));
    assert!(mixer.envelope(AudioBusId::MASTER).is_none(), "nothing analyzed yet");
    let mut analyzer = take_analyzer(&receiver).expect("an analyzer to install");
    analyzer.analyze(&[0.5; 4], 1, RATE, 0);
    assert_eq!(
        mixer.envelope(AudioBusId::MASTER),
        Some(
            AudioEnvelopeSnapshot::default()
                .with_level(0.5)
                .with_sample_rate(RATE)
                .with_dsp_sample(4)
                .with_sequence(1)
        )
    );
    assert!(mixer.envelope(AudioBusId::from_raw(9)).is_none());
    mixer.reset_envelope(AudioBusId::MASTER).unwrap();
    analyzer.analyze(&[0.0; 4], 1, RATE, 4);
    assert_eq!(
        mixer.envelope(AudioBusId::MASTER),
        Some(
            AudioEnvelopeSnapshot::default()
                .with_level(0.0)
                .with_sample_rate(RATE)
                .with_dsp_sample(8)
                .with_sequence(3)
        )
    );
    assert!(matches!(
        mixer.reset_envelope(AudioBusId::from_raw(9)),
        Err(AudioError::InvalidBus(_))
    ));
    mixer.stop_envelope(AudioBusId::MASTER).unwrap();
    assert!(take_analyzer(&receiver).is_none());
    assert!(!mixer.envelope_running(AudioBusId::MASTER));
    assert!(mixer.envelope(AudioBusId::MASTER).is_none());
    assert!(receiver.is_empty());
}
