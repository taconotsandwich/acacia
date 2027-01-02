use acacia_audio_core::engine::RawId as _;
use std::f32::consts::PI;
use std::sync::Arc;

use crate::control::AudioMixer;
use crate::fixture::MixerFixture;
use acacia_audio_analysis::AudioAnalyzer;
use acacia_audio_core::{AudioBusId, AudioError, AudioVoiceId};
use acacia_audio_mixer::config::{AudioBusConfig, AudioMixerSettings};
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, command::VoiceStart};
use acacia_audio_source_graph::MixerHost;
use acacia_audio_voice::voice::source::VoiceSource;

const RATE: u32 = 48_000;
const SLOT: usize = 1;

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
    expected_bus: AudioBusId,
    expected_slot: usize,
) -> Option<Box<dyn AudioAnalyzer>> {
    match receiver.try_recv().expect("an analyzer command") {
        AudioCommand::SetBusAnalyzer { bus, slot, analyzer } => {
            assert_eq!(bus, expected_bus);
            assert_eq!(slot, expected_slot);
            analyzer
        }
        other => panic!("unexpected {other:?}"),
    }
}

/// A stereo clip of a 1 kHz sine at `dbfs` peak for `seconds`.
fn clip(dbfs: f32, seconds: f32) -> Arc<[f32]> {
    let peak = 10.0_f32.powf(dbfs / 20.0);
    (0..(seconds * RATE as f32) as usize)
        .flat_map(|frame| {
            let value = peak * (2.0 * PI * 1000.0 * frame as f32 / RATE as f32).sin();
            [value, value]
        })
        .collect()
}

fn play(engine: &mut MixerEngine, id: u32, bus: AudioBusId, data: Arc<[f32]>) {
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(id),
            source: VoiceSource::Buffer,
            clip_data: data,
            clip_sample_rate: RATE,
            clip_channels: 2,
            start: VoiceStart {
                bus,
                ..Default::default()
            },
        })
        .unwrap();
}

/// Render `blocks` of 512 stereo frames.
fn render(engine: &mut MixerEngine, blocks: usize) {
    let mut output = vec![0.0; 512 * 2];
    for _ in 0..blocks {
        engine.render(&mut output, 512, 2, RATE);
    }
}

#[track_caller]
fn assert_close(actual: f32, expected: f32, tolerance: f32, what: &str) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{what}: {actual} against {expected}"
    );
}

/// The amplitude of the sine the bus meter saw in its last block, which the
/// tone has to fill. The mixer's center pan takes its share off the clip on
/// the way in; for a sine on both channels the amplitude is at once the
/// loudness (K-weighting is transparent at 1 kHz) and the true peak, so the
/// tap has to read this back.
fn metered_dbfs(engine: &MixerEngine, bus: AudioBusId) -> f32 {
    let meter = engine
        .graph
        .buses
        .iter()
        .find(|candidate| candidate.id == bus)
        .expect("the bus")
        .meter
        .read();
    20.0 * (meter.rms_level() * 2.0_f32.sqrt()).log10()
}

/// The mixer side started a tap and handed its analyzer to `engine`.
fn tapped(receiver: &crossbeam_channel::Receiver<AudioCommand>, bus: AudioBusId, engine: &mut MixerEngine) {
    let analyzer = take_analyzer(receiver, bus, SLOT).expect("an analyzer to install");
    engine
        .apply_command(AudioCommand::SetBusAnalyzer {
            bus,
            slot: SLOT,
            analyzer: Some(analyzer),
        })
        .unwrap();
}

#[test]
fn the_loudness_of_a_playing_voice_reaches_the_game() {
    let (mut mixer, receiver) = controls();
    let bus = mixer.find_bus("Voice").unwrap();
    assert!(mixer.loudness(bus).is_none());
    assert!(!mixer.loudness_running(bus));
    mixer.start_loudness(bus).unwrap();
    assert!(mixer.loudness_running(bus));
    assert!(mixer.loudness(bus).is_none(), "nothing measured yet");
    let mut engine = MixerEngine::new_from_config(&config());
    tapped(&receiver, bus, &mut engine);
    play(&mut engine, 1, bus, clip(-23.0, 2.1));
    render(&mut engine, 188);

    let level = metered_dbfs(&engine, bus);
    assert!(level > -30.0 && level < -20.0, "the voice reached the bus: {level}");
    let snapshot = mixer.loudness(bus).expect("a reading after 100 ms");
    assert_eq!(snapshot.sequence, 20);
    assert_eq!(snapshot.sample_rate, RATE);
    assert_close(snapshot.momentary_lufs, level, 0.2, "momentary");
    assert_close(snapshot.integrated_lufs, level, 0.2, "integrated");
    assert_close(snapshot.max_momentary_lufs, level, 0.2, "max momentary");
    assert_close(snapshot.true_peak_dbtp, level, 0.4, "true peak");
    assert_eq!(snapshot.short_term_lufs, f32::NEG_INFINITY);

    mixer.stop_loudness(bus).unwrap();
    assert!(take_analyzer(&receiver, bus, SLOT).is_none());
    assert!(!mixer.loudness_running(bus));
    assert!(mixer.loudness(bus).is_none());
    mixer.stop_loudness(bus).unwrap();
    assert!(receiver.is_empty(), "a bus without a tap sends nothing");
}

#[test]
fn a_reset_starts_the_measurement_over() {
    let (mut mixer, receiver) = controls();
    let bus = mixer.find_bus("Voice").unwrap();
    mixer.start_loudness(bus).unwrap();
    let mut engine = MixerEngine::new_from_config(&config());
    tapped(&receiver, bus, &mut engine);
    play(&mut engine, 1, bus, clip(-23.0, 1.0));
    render(&mut engine, 93);
    let loud = metered_dbfs(&engine, bus);
    render(&mut engine, 1);
    let before = mixer.loudness(bus).unwrap();
    assert_eq!(before.sequence, 10);
    assert_close(before.integrated_lufs, loud, 0.2, "before");

    mixer.reset_loudness(bus).unwrap();
    assert_eq!(
        mixer.loudness(bus).unwrap().sequence,
        10,
        "the reset waits for the render thread"
    );
    play(&mut engine, 2, bus, clip(-33.0, 1.0));
    render(&mut engine, 47);
    let quiet = metered_dbfs(&engine, bus);
    assert_close(quiet, loud - 10.0, 0.2, "the second voice is 10 dB down");
    let after = mixer.loudness(bus).unwrap();
    assert_eq!(after.sequence, 16);
    assert_close(after.momentary_lufs, quiet, 0.2, "momentary");
    assert_close(after.integrated_lufs, quiet, 0.2, "integrated");
    assert_close(after.max_momentary_lufs, quiet, 0.2, "max momentary");
    assert_close(after.true_peak_dbtp, quiet, 0.4, "the peak forgot the louder voice");
    assert!(receiver.is_empty(), "a reset needs no command");
}

#[test]
fn unknown_buses_are_refused_and_send_nothing() {
    let (mut mixer, receiver) = controls();
    assert!(matches!(
        mixer.start_loudness(AudioBusId::from_raw(7)),
        Err(AudioError::InvalidBus(_))
    ));
    assert!(matches!(
        mixer.stop_loudness(AudioBusId::from_raw(7)),
        Err(AudioError::InvalidBus(_))
    ));
    assert!(matches!(
        mixer.reset_loudness(AudioBusId::from_raw(7)),
        Err(AudioError::InvalidBus(_))
    ));
    assert!(mixer.loudness(AudioBusId::from_raw(7)).is_none());
    assert!(!mixer.loudness_running(AudioBusId::from_raw(7)));
    mixer.reset_loudness(AudioBusId::MASTER).unwrap();
    assert!(receiver.is_empty());
}

#[cfg(feature = "analysis")]
#[test]
fn spectrum_and_loudness_taps_share_a_bus() {
    use acacia_audio_analysis::AudioSpectrumOptions;

    let (mut mixer, receiver) = controls();
    mixer
        .start_spectrum(AudioBusId::MASTER, &AudioSpectrumOptions::default())
        .unwrap();
    mixer.start_loudness(AudioBusId::MASTER).unwrap();
    assert!(take_analyzer(&receiver, AudioBusId::MASTER, 0).is_some());
    assert!(take_analyzer(&receiver, AudioBusId::MASTER, SLOT).is_some());
    mixer.stop_spectrum(AudioBusId::MASTER).unwrap();
    assert!(take_analyzer(&receiver, AudioBusId::MASTER, 0).is_none());
    assert!(mixer.loudness_running(AudioBusId::MASTER));
    assert!(!mixer.spectrum_running(AudioBusId::MASTER));
    mixer.stop_loudness(AudioBusId::MASTER).unwrap();
    assert!(take_analyzer(&receiver, AudioBusId::MASTER, SLOT).is_none());
    assert!(receiver.is_empty());
}
