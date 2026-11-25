use std::path::{Path, PathBuf};
use std::sync::Arc;

use acacia_audio_analysis::AudioAnalyzer;
use acacia_audio_core::{AudioError, BusId, VoiceId};
use acacia_audio_device::{AudioMixer, AudioState};
use acacia_audio_mixer::mixer::state::MixerEngine;
use acacia_audio_mixer::{command::AudioCommand, command::VoiceStart};
use acacia_audio_mixer::{config::AudioConfig, config::BusConfig};
use acacia_audio_mixer::{mixer::capture::AudioCaptureOptions, mixer::capture::AudioCaptureStatus};
use acacia_audio_pcm::AudioCaptureFormat;
use acacia_audio_voice::voice::source::VoiceSource;
use acacia_benchmark_support::counting_alloc::{MemoryOperations, measure_memory_operations};

const RATE: u32 = 48_000;
const BLOCK: usize = 512;
const SLOT: usize = 2;

#[path = "capture_manual.rs"]
mod manual;

#[test]
fn captured_wave_speakers_and_samples_survive_wide_and_reordered_layouts() {
    use acacia_audio_core::{AudioClipMetadata, Speaker, SpeakerLayout};
    let file = Scratch::new("speaker-layout");
    let layouts = [
        SpeakerLayout::mono(),
        SpeakerLayout::new(vec![Speaker::LowFrequency]).unwrap(),
        SpeakerLayout::new(vec![Speaker::FrontRight, Speaker::FrontLeft]).unwrap(),
        SpeakerLayout::surround_5_1(),
        SpeakerLayout::surround_7_1_4(),
        SpeakerLayout::discrete(64).unwrap(),
    ];
    for layout in layouts {
        for format in [AudioCaptureFormat::Int16, AudioCaptureFormat::Float32] {
            let channels = layout.channels();
            let config = AudioConfig {
                mix_layout: Some(layout.clone()),
                ..config()
            };
            let (sender, receiver) = crossbeam_channel::bounded(4);
            let audio = AudioState::new(sender, &config);
            let mut mixer = AudioMixer::new(audio.mixer_parts(), &config).unwrap();
            mixer
                .start_capture(
                    BusId(0),
                    &file.0,
                    &AudioCaptureOptions {
                        format,
                        ..Default::default()
                    },
                )
                .unwrap();
            let mut tap = take_analyzer(&receiver, BusId(0)).unwrap();
            let samples: Vec<f32> = (0..4)
                .flat_map(|frame| {
                    (0..channels).map(move |channel| {
                        (channel + 1) as f32 / 128.0 * if frame % 2 == 0 { 1.0 } else { -1.0 }
                    })
                })
                .collect();
            let operations = measure_memory_operations(|| tap.analyze(&samples, channels, RATE, 0));
            assert_eq!((operations.allocations, operations.deallocations), (0, 0));
            let status = mixer.stop_capture(BusId(0)).unwrap().unwrap();
            assert_eq!(status.frames, 4);
            assert!(status.error.is_none(), "{status:?}");
            let bytes = std::fs::read(&file.0).unwrap();
            let metadata = AudioClipMetadata::from_wav(&bytes, 4).unwrap();
            let mut order: Vec<usize> = (0..channels).collect();
            let expected_layout = if let Some(speakers) = layout.speakers() {
                order.sort_unstable_by_key(|index| speakers[*index] as u8);
                SpeakerLayout::new(order.iter().map(|index| speakers[*index]).collect()).unwrap()
            } else {
                layout.clone()
            };
            assert_eq!(
                metadata.speaker_layout,
                layout.speakers().map(|_| expected_layout)
            );
            if layout.speakers().is_none() {
                assert_eq!(&bytes[40..44], &[0; 4]);
            }
            let (spec, actual) = read_back(&file.0);
            assert_eq!(
                (usize::from(spec.channels), spec.sample_rate),
                (channels, RATE)
            );
            let expected: Vec<f32> = samples
                .chunks_exact(channels)
                .flat_map(|frame| order.iter().map(move |index| frame[*index]))
                .collect();
            assert_eq!(actual, expected);
        }
    }
}

fn config() -> AudioConfig {
    AudioConfig {
        sample_rate: RATE,
        buffer_size: BLOCK as u32,
        buses: vec![BusConfig {
            name: "Voice".into(),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn controls() -> (AudioMixer, crossbeam_channel::Receiver<AudioCommand>) {
    let config = config();
    let (sender, receiver) = crossbeam_channel::bounded(8);
    let audio = AudioState::new(sender, &config);
    (
        AudioMixer::new(audio.mixer_parts(), &config).unwrap(),
        receiver,
    )
}

fn take_analyzer(
    receiver: &crossbeam_channel::Receiver<AudioCommand>,
    expected_bus: BusId,
) -> Option<Box<dyn AudioAnalyzer>> {
    match receiver.try_recv().expect("an analyzer command") {
        AudioCommand::SetBusAnalyzer {
            bus,
            slot,
            analyzer,
        } => {
            assert_eq!(bus, expected_bus);
            assert_eq!(slot, SLOT);
            analyzer
        }
        other => panic!("unexpected {other:?}"),
    }
}

/// The mixer side started a capture and handed its tap to `engine`.
fn tapped(
    receiver: &crossbeam_channel::Receiver<AudioCommand>,
    bus: BusId,
    engine: &mut MixerEngine,
) {
    let analyzer = take_analyzer(receiver, bus).expect("a tap to install");
    engine
        .apply_command(AudioCommand::SetBusAnalyzer {
            bus,
            slot: SLOT,
            analyzer: Some(analyzer),
        })
        .unwrap();
}

/// A file of its own for `name`, gone after the test.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let file = format!("acacia-capture-{}-{name}.wav", std::process::id());
        Self(std::env::temp_dir().join(file))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn float_options() -> AudioCaptureOptions {
    AudioCaptureOptions {
        format: AudioCaptureFormat::Float32,
        ..Default::default()
    }
}

/// A stereo clip: a ramp on the left, its mirror on the right.
fn clip(frames: usize) -> Arc<[f32]> {
    (0..frames)
        .flat_map(|frame| {
            let value = (frame % 100) as f32 / 200.0;
            [value, -value]
        })
        .collect()
}

fn play(engine: &mut MixerEngine, bus: BusId, data: Arc<[f32]>) {
    engine
        .apply_command(AudioCommand::PlayVoice {
            voice_id: VoiceId(1),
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

/// Render one block and return what `bus` put out.
fn render_block(engine: &mut MixerEngine, bus: BusId) -> Vec<f32> {
    let mut output = vec![0.0; BLOCK * 2];
    engine.render(&mut output, BLOCK, 2, RATE);
    let index = engine
        .graph
        .buses
        .iter()
        .position(|candidate| candidate.id == bus)
        .expect("the bus");
    engine.graph.buses[index].mix_buffer[..BLOCK * 2].to_vec()
}

fn read_back(path: &Path) -> (hound::WavSpec, Vec<f32>) {
    let mut reader = hound::WavReader::open(path).expect("a finished file");
    let spec = reader.spec();
    let samples = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .map(|sample| sample.unwrap())
            .collect(),
        hound::SampleFormat::Int => reader
            .samples::<i16>()
            .map(|sample| f32::from(sample.unwrap()) / 32_768.0)
            .collect(),
    };
    (spec, samples)
}

#[test]
fn a_capture_writes_what_the_bus_played() {
    let (mut mixer, receiver) = controls();
    let bus = mixer.find_bus("Voice").unwrap();
    let file = Scratch::new("played");
    mixer.start_capture(bus, &file.0, &float_options()).unwrap();
    assert!(mixer.capture_running(bus));

    let mut engine = MixerEngine::new_from_config(&config());
    tapped(&receiver, bus, &mut engine);
    play(&mut engine, bus, clip(BLOCK * 3));
    let mut expected = Vec::new();
    for _ in 0..4 {
        expected.extend(render_block(&mut engine, bus));
    }
    assert!(expected.iter().any(|&sample| sample != 0.0));

    let status = mixer.stop_capture(bus).unwrap().expect("a capture to stop");
    assert_eq!(
        status,
        AudioCaptureStatus {
            frames: BLOCK as u64 * 4,
            dropped_frames: 0,
            paused: false,
            finished: true,
            error: None,
        }
    );
    assert!(take_analyzer(&receiver, bus).is_none());
    assert!(!mixer.capture_running(bus));
    assert_eq!(mixer.capture_status(bus), None);

    let (spec, samples) = read_back(&file.0);
    assert_eq!(
        (
            spec.channels,
            spec.sample_rate,
            spec.bits_per_sample,
            spec.sample_format
        ),
        (2, RATE, 32, hound::SampleFormat::Float)
    );
    assert_eq!(samples, expected);
}

#[test]
fn int16_rounds_to_the_nearest_step() {
    let (mut mixer, receiver) = controls();
    let bus = mixer.find_bus("Voice").unwrap();
    let file = Scratch::new("int16");
    mixer
        .start_capture(bus, &file.0, &AudioCaptureOptions::default())
        .unwrap();

    let mut engine = MixerEngine::new_from_config(&config());
    tapped(&receiver, bus, &mut engine);
    play(&mut engine, bus, clip(BLOCK));
    let expected = render_block(&mut engine, bus);
    mixer.stop_capture(bus).unwrap();

    let (spec, samples) = read_back(&file.0);
    assert_eq!(
        (spec.bits_per_sample, spec.sample_format),
        (16, hound::SampleFormat::Int)
    );
    assert_eq!(samples.len(), expected.len());
    for (decoded, wanted) in samples.iter().zip(&expected) {
        assert!(
            (decoded - wanted).abs() <= 0.51 / 32_768.0,
            "{decoded} against {wanted}"
        );
    }
}

#[test]
fn pausing_omits_blocks_without_silence_or_lost_frame_counts() {
    let (mut mixer, receiver) = controls();
    let bus = mixer.find_bus("Voice").unwrap();
    let file = Scratch::new("pause-resume");
    mixer.start_capture(bus, &file.0, &float_options()).unwrap();
    let mut engine = MixerEngine::new_from_config(&config());
    tapped(&receiver, bus, &mut engine);
    play(&mut engine, bus, clip(BLOCK * 5));
    let mut expected = render_block(&mut engine, bus);
    mixer.set_capture_paused(bus, true).unwrap();
    assert!(mixer.capture_status(bus).unwrap().paused);
    assert!(mixer.capture_running(bus));
    for _ in 0..3 {
        render_block(&mut engine, bus);
    }
    mixer.set_capture_paused(bus, false).unwrap();
    assert!(!mixer.capture_status(bus).unwrap().paused);
    expected.extend(render_block(&mut engine, bus));
    mixer.set_capture_paused(bus, true).unwrap();
    let status = mixer.stop_capture(bus).unwrap().unwrap();
    assert_eq!(status.frames, BLOCK as u64 * 2);
    assert_eq!(status.dropped_frames, 0);
    assert!(!status.paused);
    assert!(status.finished && status.error.is_none());
    assert_eq!(read_back(&file.0).1, expected);
}

#[test]
fn paused_and_finished_taps_do_not_allocate_or_accept_more_audio() {
    let file = Scratch::new("pause-callback");
    let (mut tap, handle) = acacia_audio_mixer::mixer::capture::start(
        &file.0,
        &acacia_audio_core::SpeakerLayout::stereo(),
        Arc::new(acacia_audio_clock::DspClock::new(RATE)),
        &float_options(),
        None,
    )
    .unwrap();
    let block = clip(BLOCK);
    handle.set_paused(true).unwrap();
    let operations = measure_memory_operations(|| {
        tap.analyze(&block, 2, RATE, 0);
        tap.reset();
        tap.finish();
        tap.analyze(&block, 2, RATE, BLOCK as u64);
    });
    assert_eq!(operations, MemoryOperations::default());
    assert!(handle.set_paused(false).is_err());
    let status = handle.finish();
    assert_eq!((status.frames, status.dropped_frames), (0, 0));
    assert!(status.finished && !status.paused && status.error.is_none());
    assert!(read_back(&file.0).1.is_empty());
}

#[test]
fn pausing_requires_an_active_capture_on_a_valid_bus() {
    let (mut mixer, receiver) = controls();
    assert!(matches!(
        mixer.set_capture_paused(BusId(99), true),
        Err(AudioError::InvalidBus(_))
    ));
    assert!(matches!(
        mixer.set_capture_paused(BusId(0), true),
        Err(AudioError::InvalidParameter {
            name: "capture",
            ..
        })
    ));
    assert!(receiver.is_empty());
}

#[test]
fn a_full_ring_drops_frames_and_counts_them() {
    let (mut mixer, receiver) = controls();
    let bus = mixer.find_bus("Voice").unwrap();
    let file = Scratch::new("full");
    let options = AudioCaptureOptions {
        buffer_ms: 1,
        ..float_options()
    };
    mixer.start_capture(bus, &file.0, &options).unwrap();

    let mut engine = MixerEngine::new_from_config(&config());
    tapped(&receiver, bus, &mut engine);
    play(&mut engine, bus, clip(BLOCK * 4));
    for _ in 0..4 {
        render_block(&mut engine, bus);
    }
    let status = mixer.stop_capture(bus).unwrap().unwrap();
    assert_eq!(status.frames + status.dropped_frames, BLOCK as u64 * 4);
    assert!(status.dropped_frames >= (BLOCK - 48) as u64, "{status:?}");
    assert!(status.finished && status.error.is_none(), "{status:?}");
    let (_, samples) = read_back(&file.0);
    assert_eq!(samples.len() as u64, status.frames * 2);
}

#[test]
fn the_tap_never_allocates_on_the_callback() {
    let file = Scratch::new("callback");
    let options = AudioCaptureOptions {
        buffer_ms: 10,
        ..float_options()
    };
    let (mut tap, handle) = acacia_audio_mixer::mixer::capture::start(
        &file.0,
        &acacia_audio_core::SpeakerLayout::stereo(),
        Arc::new(acacia_audio_clock::DspClock::new(RATE)),
        &options,
        None,
    )
    .unwrap();
    let block = clip(BLOCK);
    let operations = measure_memory_operations(|| {
        for _ in 0..4 {
            tap.analyze(&block, 2, RATE, 0);
        }
        tap.reset();
    });
    assert_eq!(operations, MemoryOperations::default());
    let status = handle.finish();
    assert!(status.finished);
    assert_eq!(status.frames + status.dropped_frames, BLOCK as u64 * 4);
}

#[test]
fn a_block_of_another_shape_is_dropped() {
    let file = Scratch::new("shape");
    let (mut tap, handle) = acacia_audio_mixer::mixer::capture::start(
        &file.0,
        &acacia_audio_core::SpeakerLayout::stereo(),
        Arc::new(acacia_audio_clock::DspClock::new(RATE)),
        &float_options(),
        None,
    )
    .unwrap();
    tap.analyze(&[0.5; 6], 3, RATE, 0);
    tap.analyze(&[0.5; 4], 2, 44_100, 0);
    let status = handle.finish();
    assert_eq!((status.frames, status.dropped_frames), (0, 4));
    let (spec, samples) = read_back(&file.0);
    assert_eq!(spec.channels, 2);
    assert!(samples.is_empty());
}

#[test]
fn an_unwritable_path_is_refused() {
    let (mut mixer, receiver) = controls();
    let bus = mixer.find_bus("Voice").unwrap();
    let path = std::env::temp_dir()
        .join("acacia-capture-no-such-dir")
        .join("take.wav");
    let error = mixer
        .start_capture(bus, &path, &float_options())
        .unwrap_err();
    assert!(matches!(error, AudioError::Io(_)), "{error}");
    assert!(receiver.is_empty());
    assert!(!mixer.capture_running(bus));
}

#[test]
fn unknown_buses_and_bad_options_are_refused_before_the_file_exists() {
    let (mut mixer, receiver) = controls();
    let bus = mixer.find_bus("Voice").unwrap();
    let file = Scratch::new("refused");
    assert!(matches!(
        mixer.start_capture(BusId(99), &file.0, &float_options()),
        Err(AudioError::InvalidBus(_))
    ));
    assert!(matches!(
        mixer.stop_capture(BusId(99)),
        Err(AudioError::InvalidBus(_))
    ));
    let options = AudioCaptureOptions {
        buffer_ms: 0,
        ..Default::default()
    };
    assert!(matches!(
        mixer.start_capture(bus, &file.0, &options),
        Err(AudioError::InvalidParameter {
            name: "buffer_ms",
            ..
        })
    ));
    assert!(!file.0.exists());
    assert_eq!(mixer.stop_capture(bus).unwrap(), None);
    assert_eq!(mixer.capture_status(bus), None);
    assert!(receiver.is_empty());
}

#[test]
fn a_second_start_closes_the_first_file_and_the_mixer_closes_the_last() {
    let (mut mixer, receiver) = controls();
    let bus = mixer.find_bus("Voice").unwrap();
    let first = Scratch::new("first");
    let second = Scratch::new("second");
    mixer
        .start_capture(bus, &first.0, &float_options())
        .unwrap();
    let mut first_tap = take_analyzer(&receiver, bus).unwrap();
    first_tap.analyze(&clip(BLOCK), 2, RATE, 0);

    mixer
        .start_capture(bus, &second.0, &float_options())
        .unwrap();
    let (_, samples) = read_back(&first.0);
    assert_eq!(samples.len(), BLOCK * 2, "the first file is complete");
    drop(first_tap);

    let mut second_tap = take_analyzer(&receiver, bus).unwrap();
    second_tap.analyze(&clip(BLOCK), 2, RATE, 0);
    drop(mixer);
    let (_, samples) = read_back(&second.0);
    assert_eq!(samples.len(), BLOCK * 2, "the second closed with the mixer");
    drop(second_tap);
}

#[test]
fn the_file_closes_when_the_tap_is_gone() {
    let (mut mixer, receiver) = controls();
    let bus = mixer.find_bus("Voice").unwrap();
    let file = Scratch::new("gone");
    mixer.start_capture(bus, &file.0, &float_options()).unwrap();
    let mut tap = take_analyzer(&receiver, bus).unwrap();
    tap.analyze(&clip(BLOCK), 2, RATE, 0);
    drop(tap);

    crate::workloads::wait::wait_until("the writer noticed the tap went", None, || {
        (mixer.capture_status(bus).unwrap().finished).then_some(())
    });
    let status = mixer.stop_capture(bus).unwrap().unwrap();
    assert_eq!(status.frames, BLOCK as u64);
    assert!(status.error.is_none());
    let (_, samples) = read_back(&file.0);
    assert_eq!(samples.len(), BLOCK * 2);
}
