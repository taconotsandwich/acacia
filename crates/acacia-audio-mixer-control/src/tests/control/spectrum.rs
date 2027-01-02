use acacia_audio_core::engine::RawId as _;
use std::f32::consts::PI;

use crate::control::AudioMixer;
use crate::fixture::MixerFixture;
use acacia_audio_analysis::AudioAnalyzer;
use acacia_audio_analysis::{AudioSpectrumOptions, AudioSpectrumWindow};
use acacia_audio_core::{AudioBusId, AudioError, AudioVoiceId};
use acacia_audio_mixer::config::{AudioBusConfig, AudioMixerSettings};
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, command::VoiceStart};
use acacia_audio_source_graph::MixerHost;
use acacia_audio_voice::voice::source::VoiceSource;

const RATE: u32 = 48_000;
const BIN: usize = 43;

fn config() -> AudioMixerSettings {
    AudioMixerSettings {
        sample_rate: RATE,
        buffer_size: 512,
        buses: vec![AudioBusConfig {
            name: "Voice".into(),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn controls() -> (AudioMixer<MixerHost>, crossbeam_channel::Receiver<AudioCommand>) {
    let config = config();
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let fixture = MixerFixture::new(sender, &config);
    (AudioMixer::new(fixture.parts(), &config).unwrap(), receiver)
}

fn take_analyzer(
    receiver: &crossbeam_channel::Receiver<AudioCommand>,
    expected: AudioBusId,
) -> Option<Box<dyn AudioAnalyzer>> {
    match receiver.try_recv().expect("an analyzer command") {
        AudioCommand::SetBusAnalyzer { bus, slot, analyzer } => {
            assert_eq!(bus, expected);
            assert_eq!(slot, 0);
            analyzer
        }
        other => panic!("unexpected {other:?}"),
    }
}

fn sine(frames: usize) -> Vec<f32> {
    let hz = BIN as f32 * RATE as f32 / 2048.0;
    (0..frames)
        .map(|frame| 0.5 * (2.0 * PI * hz * frame as f32 / RATE as f32).sin())
        .collect()
}

#[test]
fn the_spectrum_of_a_playing_voice_reaches_the_game() {
    let (mut mixer, receiver) = controls();
    let bus = mixer.find_bus("Voice").unwrap();
    assert!(mixer.spectrum(bus).is_none());
    assert!(!mixer.spectrum_running(bus));
    mixer.start_spectrum(bus, &AudioSpectrumOptions::default()).unwrap();
    assert!(mixer.spectrum_running(bus));
    assert!(mixer.spectrum(bus).is_none(), "nothing analyzed yet");
    let analyzer = take_analyzer(&receiver, bus).expect("an analyzer to install");

    let mut engine = MixerEngine::new_from_config(&config());
    engine
        .apply_command(AudioCommand::SetBusAnalyzer {
            bus,
            slot: 0,
            analyzer: Some(analyzer),
        })
        .unwrap();
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(1),
            source: VoiceSource::Buffer,
            clip_data: sine(8192).into(),
            clip_sample_rate: RATE,
            clip_channels: 1,
            start: VoiceStart {
                bus,
                ..Default::default()
            },
        })
        .unwrap();
    let mut output = vec![0.0; 512 * 2];
    for _ in 0..8 {
        engine.render(&mut output, 512, 2, RATE);
    }

    let snapshot = mixer.spectrum(bus).expect("a snapshot after four hops");
    assert_eq!(snapshot.sequence, 4);
    assert_eq!(snapshot.sample_rate, RATE);
    assert_eq!(snapshot.window_size, 2048);
    let (hz, magnitude) = snapshot.peak().unwrap();
    assert_eq!(hz, BIN as f32 * RATE as f32 / 2048.0);
    let level = engine.graph.buses[1].meter.read().peak_level();
    assert!(level > 0.1, "the voice reached the bus: {level}");
    assert!(
        (magnitude - level).abs() < 0.05 * level + 0.005,
        "spectrum {magnitude} against meter {level}"
    );
    let mut reused = snapshot.clone();
    assert!(mixer.read_spectrum(bus, &mut reused));
    assert_eq!(reused, snapshot);

    mixer.stop_spectrum(bus).unwrap();
    assert!(take_analyzer(&receiver, bus).is_none());
    assert!(!mixer.spectrum_running(bus));
    assert!(mixer.spectrum(bus).is_none());
    assert!(!mixer.read_spectrum(bus, &mut reused));
    mixer.stop_spectrum(bus).unwrap();
    assert!(receiver.is_empty(), "a bus without a tap sends nothing");
}

#[test]
fn bad_buses_and_options_send_nothing() {
    let (mut mixer, receiver) = controls();
    assert!(matches!(
        mixer.start_spectrum(AudioBusId::from_raw(7), &AudioSpectrumOptions::default()),
        Err(AudioError::InvalidBus(_))
    ));
    assert!(matches!(
        mixer.stop_spectrum(AudioBusId::from_raw(7)),
        Err(AudioError::InvalidBus(_))
    ));
    let options = AudioSpectrumOptions {
        window_size: 1000,
        ..Default::default()
    };
    assert!(matches!(
        mixer.start_spectrum(AudioBusId::MASTER, &options),
        Err(AudioError::InvalidParameter {
            name: "window_size",
            ..
        })
    ));
    assert!(receiver.is_empty());
    assert!(!mixer.spectrum_running(AudioBusId::MASTER));
}

#[test]
fn starting_again_replaces_the_tap() {
    let (mut mixer, receiver) = controls();
    let small = AudioSpectrumOptions {
        window_size: 256,
        ..Default::default()
    };
    mixer.start_spectrum(AudioBusId::MASTER, &small).unwrap();
    let first = take_analyzer(&receiver, AudioBusId::MASTER).unwrap();
    let wide = AudioSpectrumOptions {
        window_size: 512,
        window: AudioSpectrumWindow::Blackman,
        hop_size: 64,
        ..Default::default()
    };
    mixer.start_spectrum(AudioBusId::MASTER, &wide).unwrap();
    let mut second = take_analyzer(&receiver, AudioBusId::MASTER).unwrap();
    drop(first);
    second.analyze(&[0.0; 64], 1, RATE, 0);
    let snapshot = mixer.spectrum(AudioBusId::MASTER).unwrap();
    assert_eq!(snapshot.window_size, 512);
    assert_eq!(snapshot.magnitudes.len(), 257);
    assert_eq!(snapshot.sequence, 1);
}
