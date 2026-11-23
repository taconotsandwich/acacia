use super::*;
use acacia_audio_core::channels::Speaker;
use acacia_audio_core::channels::SpeakerLayout;
use acacia_audio_device::AudioMixer;
use acacia_audio_device::command_capture::AudioCommandCaptureLog;
use acacia_audio_device::command_capture::AudioCommandReplay;
use acacia_audio_device::command_capture::RecordedAudioCommand;
use acacia_audio_mixer::command_capture::AudioCheckpointStatus;
use acacia_audio_mixer::command_capture::AudioCommandCaptureOptions;
use acacia_audio_mixer::command_capture::RecordedAnalyzerDefinition;
use acacia_audio_mixer::command_capture::RecordedAnalyzerEvent;
use acacia_audio_mixer::config::AudioConfig;
#[cfg(feature = "wav")]
use acacia_audio_mixer::mixer::capture::AudioCaptureFormat;
#[cfg(feature = "wav")]
use acacia_audio_mixer::mixer::capture::AudioCaptureOptions;
use acacia_audio_mixer::state::options::PlayOptions;
use std::path::PathBuf;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "acacia-command-capture-files-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn replay_finished(
    log: AudioCommandCaptureLog,
    expected: &[f32],
    chunk: usize,
    scratch: &Scratch,
) -> (AudioCommandReplay, u64) {
    assert_eq!(log.status.unavailable, 0);
    assert_eq!(log.status.missed_input_observations, 0);
    let id = log
        .checkpoint
        .as_ref()
        .unwrap()
        .analyzers()
        .map(|analyzer| analyzer.id)
        .chain(
            log.commands
                .iter()
                .filter_map(|record| match &record.command {
                    RecordedAudioCommand::Analyzer { command } => {
                        command.analyzer.as_ref().map(|analyzer| analyzer.id)
                    }
                    _ => None,
                }),
        )
        .next()
        .unwrap();
    let encoded = serde_json::to_vec(&log).unwrap();
    let mut replay = AudioCommandReplay::new(
        serde_json::from_slice(&encoded).unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    assert!(
        replay
            .export_capture(id, scratch.path("early.wav"))
            .is_err()
    );
    assert!(!scratch.path("early.wav").exists());
    let mut pcm = Vec::new();
    while !replay.is_finished() {
        let mut output = vec![0.0; chunk * 2];
        let frames = replay.render(&mut output).unwrap();
        pcm.extend_from_slice(&output[..frames * 2]);
    }
    assert_eq!(pcm, expected);
    (replay, id)
}

#[test]
fn command_capture_replays_file_pcm_pauses_drops_encoding_and_speaker_order() {
    for format in [AudioCaptureFormat::Int16, AudioCaptureFormat::Float32] {
        for layout in [
            SpeakerLayout::stereo(),
            SpeakerLayout::new(vec![Speaker::FrontRight, Speaker::FrontLeft]).unwrap(),
        ] {
            let scratch = Scratch::new();
            let config = AudioConfig {
                buffer_size: 64,
                physical_voices: 4,
                virtual_voices: 4,
                mix_layout: Some(layout),
                ..Default::default()
            };
            let mut run = Run::configured(config.clone());
            let mut mixer = AudioMixer::new(&run.audio, &config).unwrap();
            let capture = run.audio.capture_commands(Default::default()).unwrap();
            mixer
                .start_capture(
                    BusId(0),
                    scratch.path("original.wav"),
                    &AudioCaptureOptions {
                        format,
                        buffer_ms: 1,
                    },
                )
                .unwrap();
            run.audio
                .play(
                    &clip(),
                    &PlayOptions {
                        pan: 0.6,
                        volume: 3.0,
                        looping: true,
                        ..Default::default()
                    },
                )
                .unwrap();
            for frames in [257, 113, 91] {
                run.render(frames);
            }
            mixer.set_capture_paused(BusId(0), true).unwrap();
            run.render(73);
            mixer.set_capture_paused(BusId(0), false).unwrap();
            run.render(377);
            let native = mixer.stop_capture(BusId(0)).unwrap().unwrap();
            assert!(native.finished && native.error.is_none());
            assert!(native.dropped_frames > 0);
            assert_eq!(native.frames + native.dropped_frames, 838);
            run.render(17);
            capture.stop();
            let log = capture.snapshot();
            let original = std::fs::read(scratch.path("original.wav")).unwrap();
            std::fs::write(
                scratch.path("original.wav"),
                b"preserve original destination",
            )
            .unwrap();
            for chunk in [1, 37, 1024] {
                let (mut replay, id) = replay_finished(log.clone(), &run.samples, chunk, &scratch);
                assert_eq!(
                    std::fs::read(scratch.path("original.wav")).unwrap(),
                    b"preserve original destination"
                );
                assert!(
                    replay
                        .export_capture(id, scratch.path("missing/export.wav"))
                        .is_err()
                );
                assert!(!scratch.path("missing/export.wav").exists());
                assert_eq!(
                    replay
                        .export_capture(id, scratch.path("replay.wav"))
                        .unwrap(),
                    native
                );
                assert_eq!(std::fs::read(scratch.path("replay.wav")).unwrap(), original);
                assert_eq!(
                    replay
                        .export_capture(id, scratch.path("again.wav"))
                        .unwrap(),
                    native
                );
                assert_eq!(std::fs::read(scratch.path("again.wav")).unwrap(), original);
                assert!(
                    replay
                        .export_capture(u64::MAX, scratch.path("unknown.wav"))
                        .is_err()
                );
                assert!(!scratch.path("unknown.wav").exists());
            }
        }
    }
}

#[test]
fn command_capture_replays_empty_stopped_paused_and_mismatched_file_taps() {
    for mode in 0..3 {
        let scratch = Scratch::new();
        let mut run = Run::new();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        let layout = if mode == 2 {
            SpeakerLayout::mono()
        } else {
            SpeakerLayout::stereo()
        };
        let (mut tap, handle) = acacia_audio_mixer::mixer::capture::start(
            &scratch.path("original.wav"),
            &layout,
            run.audio.clock_handle(),
            &AudioCaptureOptions::default(),
            None,
        )
        .unwrap();
        acacia_audio_mixer::mixer::analysis::AudioAnalyzer::reset(&mut tap);
        run.audio
            .try_send(AudioCommand::SetBusAnalyzer {
                bus: BusId(0),
                slot: 2,
                analyzer: Some(Box::new(tap)),
            })
            .unwrap();
        run.audio.play(&clip(), &PlayOptions::default()).unwrap();
        let mut handle = Some(handle);
        let early = if mode == 0 {
            Some(handle.take().unwrap().finish())
        } else {
            None
        };
        if mode == 1 {
            handle.as_ref().unwrap().set_paused(true).unwrap();
        }
        run.render(133);
        let native = early.unwrap_or_else(|| handle.take().unwrap().finish());
        capture.stop();
        assert_eq!(native.frames, 0);
        assert_eq!(native.dropped_frames, if mode == 2 { 133 } else { 0 });
        let (mut replay, id) = replay_finished(capture.snapshot(), &run.samples, 11, &scratch);
        assert_eq!(
            replay
                .export_capture(id, scratch.path("replay.wav"))
                .unwrap(),
            native
        );
        assert_eq!(
            std::fs::read(scratch.path("original.wav")).unwrap(),
            std::fs::read(scratch.path("replay.wav")).unwrap()
        );
    }
}

#[test]
fn command_capture_rejects_invalid_file_recipes_and_incomplete_write_decisions() {
    let scratch = Scratch::new();
    let mut run = Run::new();
    let capture = run.audio.capture_commands(Default::default()).unwrap();
    let (tap, handle) = acacia_audio_mixer::mixer::capture::start(
        &scratch.path("original.wav"),
        &SpeakerLayout::stereo(),
        run.audio.clock_handle(),
        &AudioCaptureOptions::default(),
        None,
    )
    .unwrap();
    run.audio
        .try_send(AudioCommand::SetBusAnalyzer {
            bus: BusId(0),
            slot: 2,
            analyzer: Some(Box::new(tap)),
        })
        .unwrap();
    run.render(133);
    handle.finish();
    capture.stop();
    let log = capture.snapshot();
    let write = log
        .analyzer_observations
        .iter()
        .position(|observation| matches!(observation.event, RecordedAnalyzerEvent::FileWrite(_)))
        .unwrap();
    for fault in 0..5 {
        let mut malformed = log.clone();
        if fault < 2 {
            let RecordedAudioCommand::Analyzer { command } = &mut malformed.commands[0].command
            else {
                panic!()
            };
            let RecordedAnalyzerDefinition::FileCapture {
                options,
                sample_rate,
                ..
            } = &mut command.analyzer.as_mut().unwrap().definition
            else {
                panic!()
            };
            if fault == 0 {
                options.buffer_ms = 0;
            } else {
                *sample_rate = 0;
            }
        } else {
            let RecordedAnalyzerEvent::FileWrite(write) =
                &mut malformed.analyzer_observations[write].event
            else {
                panic!()
            };
            match fault {
                2 => write.accepted = write.frames + 1,
                3 => write.paused = true,
                4 => write.frames = usize::MAX,
                _ => unreachable!(),
            }
        }
        assert!(
            AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).is_err(),
            "fault {fault}"
        );
    }
    for fault in 0..3 {
        let mut malformed = log.clone();
        match fault {
            0 => {
                malformed.analyzer_observations.remove(write);
            }
            1 => {
                malformed
                    .analyzer_observations
                    .push(malformed.analyzer_observations[write]);
            }
            2 => {
                let RecordedAnalyzerEvent::FileWrite(write) =
                    &mut malformed.analyzer_observations[write].event
                else {
                    panic!()
                };
                write.frames += 1;
            }
            _ => unreachable!(),
        }
        let mut replay =
            AudioCommandReplay::new(malformed, &acacia_audio_core::AudioMemory::default()).unwrap();
        assert!(replay.render(&mut [0.0; 1024]).is_err(), "fault {fault}");
        assert!(replay.render(&mut [0.0; 2]).is_err());
        assert!(
            replay
                .export_capture(1, scratch.path("failed.wav"))
                .is_err()
        );
        assert!(!scratch.path("failed.wav").exists());
    }
}

#[test]
fn command_capture_file_observation_exhaustion_preserves_native_writing() {
    let scratch = Scratch::new();
    let mut run = Run::new();
    let capture = run
        .audio
        .capture_commands(AudioCommandCaptureOptions {
            max_input_bytes: 256,
            ..Default::default()
        })
        .unwrap();
    let (tap, handle) = acacia_audio_mixer::mixer::capture::start(
        &scratch.path("original.wav"),
        &SpeakerLayout::stereo(),
        run.audio.clock_handle(),
        &AudioCaptureOptions {
            buffer_ms: 1,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    run.audio
        .try_send(AudioCommand::SetBusAnalyzer {
            bus: BusId(0),
            slot: 2,
            analyzer: Some(Box::new(tap)),
        })
        .unwrap();
    run.render(257);
    let status = handle.finish();
    assert!(status.finished && status.error.is_none());
    assert_eq!(status.frames + status.dropped_frames, 257);
    let decoded = hound::WavReader::open(scratch.path("original.wav")).unwrap();
    assert_eq!(u64::from(decoded.duration()), status.frames);
    capture.stop();
    let log = capture.snapshot();
    assert!(log.status.missed_input_observations > 0);
    assert!(AudioCommandReplay::new(log, &acacia_audio_core::AudioMemory::default()).is_err());
}

#[test]
fn command_capture_file_start_validates_wave_rate_before_allocating_the_ring() {
    let scratch = Scratch::new();
    for format in [AudioCaptureFormat::Int16, AudioCaptureFormat::Float32] {
        assert!(matches!(
            acacia_audio_mixer::mixer::capture::start(
                &scratch.path("invalid.wav"),
                &SpeakerLayout::stereo(),
                std::sync::Arc::new(acacia_audio_mixer::clock::DspClock::new(u32::MAX)),
                &AudioCaptureOptions {
                    format,
                    buffer_ms: u32::MAX
                },
                None,
            ),
            Err(AudioError::InvalidParameter {
                name: "sample_rate",
                ..
            })
        ));
        assert!(!scratch.path("invalid.wav").exists());
    }
}

#[test]
fn command_capture_checkpoint_exports_existing_file_taps_without_their_earlier_pcm() {
    for format in [AudioCaptureFormat::Int16, AudioCaptureFormat::Float32] {
        let scratch = Scratch::new();
        let config = AudioConfig {
            buffer_size: 64,
            physical_voices: 4,
            virtual_voices: 4,
            mix_layout: Some(
                SpeakerLayout::new(vec![Speaker::FrontRight, Speaker::FrontLeft]).unwrap(),
            ),
            ..Default::default()
        };
        let mut run = Run::configured(config.clone());
        let mut mixer = AudioMixer::new(&run.audio, &config).unwrap();
        mixer
            .start_capture(
                BusId(0),
                scratch.path("original.wav"),
                &AudioCaptureOptions {
                    format,
                    buffer_ms: 1,
                },
            )
            .unwrap();
        run.audio
            .play(
                &clip(),
                &PlayOptions {
                    looping: true,
                    pan: 0.6,
                    ..Default::default()
                },
            )
            .unwrap();
        run.render(137);
        let prior = 137 - mixer.capture_status(BusId(0)).unwrap().dropped_frames;
        mixer.set_capture_paused(BusId(0), true).unwrap();
        let capture = run.audio.capture_commands(Default::default()).unwrap();
        run.samples.clear();
        run.render(73);
        mixer.set_capture_paused(BusId(0), false).unwrap();
        for frames in [117, 293, 37] {
            run.render(frames);
        }
        let native = mixer.stop_capture(BusId(0)).unwrap().unwrap();
        run.render(19);
        capture.stop();
        let log = capture.snapshot();
        assert_eq!(log.status.checkpoint, AudioCheckpointStatus::Ready);
        let admitted: u64 = log
            .analyzer_observations
            .iter()
            .filter_map(|o| match o.event {
                RecordedAnalyzerEvent::FileWrite(write) => Some(write.accepted as u64),
                _ => None,
            })
            .sum();
        assert_eq!(native.frames, prior + admitted);
        for chunk in [1, 257] {
            let (mut replay, id) = replay_finished(log.clone(), &run.samples, chunk, &scratch);
            let result = replay
                .export_capture(id, scratch.path("replay.wav"))
                .unwrap();
            assert_eq!(result.frames, admitted);
            assert_eq!(result.dropped_frames, native.dropped_frames);
            let mut original = hound::WavReader::open(scratch.path("original.wav")).unwrap();
            let mut replayed = hound::WavReader::open(scratch.path("replay.wav")).unwrap();
            assert_eq!(original.spec(), replayed.spec());
            match format {
                AudioCaptureFormat::Int16 => assert_eq!(
                    original
                        .samples::<i16>()
                        .skip(prior as usize * 2)
                        .collect::<Result<Vec<_>, _>>()
                        .unwrap(),
                    replayed
                        .samples::<i16>()
                        .collect::<Result<Vec<_>, _>>()
                        .unwrap(),
                ),
                AudioCaptureFormat::Float32 => assert_eq!(
                    original
                        .samples::<f32>()
                        .skip(prior as usize * 2)
                        .collect::<Result<Vec<_>, _>>()
                        .unwrap(),
                    replayed
                        .samples::<f32>()
                        .collect::<Result<Vec<_>, _>>()
                        .unwrap(),
                ),
            }
        }
    }
}
