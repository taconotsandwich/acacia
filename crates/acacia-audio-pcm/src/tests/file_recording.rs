use super::*;
use acacia_audio_analysis::AudioAnalyzer;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn start_at(path: &Path, max_frames: u64) -> (crate::Tap, AudioFileRecording) {
    start(
        path,
        AudioPcmFormat {
            sample_rate: 48_000,
            channels: 2,
        },
        Arc::new(acacia_audio_clock::DspClock::new(48_000)),
        AudioFileRecordingOptions {
            max_frames,
            ..Default::default()
        },
        None,
    )
    .unwrap()
}

fn events(path: &Path) -> Vec<AudioFileRecordingEvent> {
    std::fs::read_to_string(AudioFileRecording::timing_path(path))
        .unwrap()
        .lines()
        .map(|line| AudioFileRecordingEvent::parse(line).unwrap())
        .collect()
}

#[test]
fn file_recording_retains_exact_stamped_spans_and_finalizes_without_frame_pumping() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("take.wav");
    let (mut tap, recording) = start_at(&path, 16);
    let operations = measure_memory_operations(|| {
        tap.write_stamped(
            &[0.25, -0.25, 0.5, -0.5],
            AudioPcmRead {
                source_frame: 100,
                dsp_sample: 500,
                dsp_sample_rate: 96_000,
                host_time_nanos: 1_000_000_000,
                timestamp_source: crate::AudioTimestampSource::Host,
                ..Default::default()
            },
        );
        tap.write_stamped(
            &[0.75, -0.75],
            AudioPcmRead {
                source_frame: 107,
                dsp_sample: 514,
                dsp_sample_rate: 96_000,
                host_time_nanos: 1_000_145_833,
                discontinuous: true,
                timestamp_source: crate::AudioTimestampSource::Host,
                ..Default::default()
            },
        );
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(tap);
    let status = recording.finish();
    assert_eq!(
        (status.frames, status.dropped_frames, status.discontinuities),
        (3, 5, 1)
    );
    assert!(status.finished && !status.limit_reached && status.error.is_none());
    let wav = hound::WavReader::open(&path).unwrap();
    assert_eq!((wav.spec().sample_rate, wav.spec().channels), (48_000, 2));
    assert_eq!(
        wav.into_samples::<f32>().collect::<Result<Vec<_>, _>>().unwrap(),
        [0.25, -0.25, 0.5, -0.5, 0.75, -0.75]
    );
    let spans = events(&path);
    let managed_fixture: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../dotnet/Acacia/Engine/Tests/Fixtures/audio-file-recording-events.json"
    ))
    .unwrap();
    assert_eq!(serde_json::to_value(&spans).unwrap(), managed_fixture);
    let AudioFileRecordingEvent::Frames { file_frame, read } = &spans[1] else {
        panic!("first span")
    };
    assert_eq!(
        (
            *file_frame,
            read.frames,
            read.source_frame,
            read.dsp_sample,
            read.dsp_sample_rate,
            read.host_time_nanos,
            read.timestamp_source
        ),
        (0, 2, 100, 500, 96_000, 1_000_000_000, crate::AudioTimestampSource::Host)
    );
    assert_eq!(spans.last(), Some(&AudioFileRecordingEvent::Finished { status }));
}

#[test]
fn file_recording_limit_is_a_whole_frame_prefix_and_stop_does_not_stop_the_source() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("limit.wav");
    let (mut tap, recording) = start_at(&path, 3);
    tap.analyze(&[0.25; 12], 2, 48_000, 0);
    let status = recording.finish();
    assert_eq!(status.frames, 3);
    assert_eq!((status.dropped_frames, status.discontinuities), (0, 0));
    assert!(status.limit_reached && status.finished && status.error.is_none());
    tap.analyze(&[0.5; 4], 2, 48_000, 6);
    assert_eq!(hound::WavReader::open(&path).unwrap().duration(), 3);
    let (mut tap, recording) = start_at(&directory.path().join("stop.wav"), 8);
    tap.analyze(&[0.25; 4], 2, 48_000, 0);
    recording.stop();
    tap.analyze(&[0.5; 4], 2, 48_000, 2);
    assert_eq!(recording.finish().frames, 2);
}

#[test]
fn new_file_recording_preserves_existing_audio_and_timing_files() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("existing.wav");
    for timing_exists in [false, true] {
        std::fs::write(&path, b"original audio").unwrap();
        let timing = AudioFileRecording::timing_path(&path);
        if timing_exists {
            std::fs::write(&timing, b"original timing").unwrap();
        }
        assert!(
            start(
                &path,
                AudioPcmFormat {
                    sample_rate: 48_000,
                    channels: 1
                },
                Arc::new(acacia_audio_clock::DspClock::new(48_000)),
                AudioFileRecordingOptions::default(),
                None
            )
            .is_err()
        );
        assert_eq!(std::fs::read(&path).unwrap(), b"original audio");
        if timing_exists {
            assert_eq!(std::fs::read(timing).unwrap(), b"original timing");
        } else {
            assert!(!timing.exists());
        }
    }
}

#[test]
fn file_recording_validates_queue_and_riff_budgets_before_creating_files() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("invalid.wav");
    for (buffer_ms, max_frames) in [(0, 1), (10_001, 1), (1, 0), (1, u64::MAX)] {
        assert!(
            start(
                &path,
                AudioPcmFormat {
                    sample_rate: 48_000,
                    channels: 2
                },
                Arc::new(acacia_audio_clock::DspClock::new(48_000)),
                AudioFileRecordingOptions {
                    buffer_ms,
                    max_frames,
                    ..Default::default()
                },
                None
            )
            .is_err()
        );
        assert!(!path.exists());
        assert!(!AudioFileRecording::timing_path(&path).exists());
    }
    let memory = acacia_audio_core::AudioMemory::default();
    memory
        .set_limit(Some(acacia_audio_core::AudioMemoryCategory::Recording), 0)
        .unwrap();
    assert!(matches!(
        start(
            &path,
            AudioPcmFormat {
                sample_rate: 48_000,
                channels: 2
            },
            Arc::new(acacia_audio_clock::DspClock::new(48_000)),
            AudioFileRecordingOptions::default(),
            Some(&memory)
        ),
        Err(AudioError::MemoryBudget { .. })
    ));
    assert!(!path.exists());
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn file_recording_reports_queue_overflow_even_when_there_is_no_later_span() {
    // Run the prepared worker only after overflowing a tiny queue, so the
    // result is independent of disk and thread scheduling speed.
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("overflow.wav");
    let format = AudioPcmFormat {
        sample_rate: 48_000,
        channels: 2,
    };
    let options = AudioFileRecordingOptions::default();
    let (mut tap, subscription) = crate::subscribe(
        format,
        Arc::new(acacia_audio_clock::DspClock::new(48_000)),
        crate::AudioPcmOptions { capacity_frames: 4 },
        None,
    )
    .unwrap();
    tap.analyze(&[0.25; 16], 2, 48_000, 0);
    drop(tap);
    let shared = Shared::default();
    worker::Prepared::new(&path, format, options, None)
        .unwrap()
        .run(subscription, options, &shared);
    let status = shared.status.lock().unwrap().clone();
    assert_eq!((status.frames, status.queue_dropped_frames), (4, 4));
    assert!(status.finished && status.error.is_none());
    assert_eq!(hound::WavReader::open(path).unwrap().duration(), 4);
}

#[test]
fn file_recording_source_shutdown_completes_without_join_or_stop() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("shutdown.wav");
    let (mut tap, recording) = start_at(&path, 8);
    tap.analyze(&[0.25; 4], 2, 48_000, 0);
    drop(tap);
    let status = recording.shared.status.lock().unwrap();
    let (status, _) = recording
        .shared
        .finished
        .wait_timeout_while(status, crate::wait::PATIENCE, |status| !status.finished)
        .unwrap();
    assert!(status.finished, "recording writer did not finish after source shutdown");
    drop(status);
    assert_eq!(recording.status().frames, 2);
    assert_eq!(hound::WavReader::open(&path).unwrap().duration(), 2);
    assert!(matches!(
        events(&path).last(),
        Some(AudioFileRecordingEvent::Finished { .. })
    ));
}

#[test]
fn file_recording_memory_depends_on_queue_capacity_not_take_duration() {
    let directory = tempfile::tempdir().unwrap();
    let memory = acacia_audio_core::AudioMemory::default();
    let mut reserved = Vec::new();
    for max_frames in [48_000_u64, 48_000 * 60 * 60] {
        let path = directory.path().join(format!("{max_frames}.wav"));
        let (tap, recording) = start(
            &path,
            AudioPcmFormat {
                sample_rate: 48_000,
                channels: 1,
            },
            Arc::new(acacia_audio_clock::DspClock::new(48_000)),
            AudioFileRecordingOptions {
                max_frames,
                ..Default::default()
            },
            Some(&memory),
        )
        .unwrap();
        reserved.push(memory.usage(None).reserved_bytes);
        assert!(recording.finish().error.is_none());
        drop(tap);
        assert_eq!(memory.usage(None).reserved_bytes, 0);
    }
    assert!(reserved[0] > 0);
    assert_eq!(reserved[0], reserved[1]);
}

#[test]
fn a_marked_discontinuity_is_counted_even_when_the_source_frames_are_contiguous() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("marked.wav");
    let (mut tap, recording) = start_at(&path, 16);
    tap.write_stamped(&[0.25, -0.25], AudioPcmRead::default());
    tap.write_stamped(
        &[0.5, -0.5],
        AudioPcmRead {
            source_frame: 1,
            discontinuous: true,
            ..Default::default()
        },
    );
    drop(tap);
    let status = recording.finish();
    assert_eq!(
        (status.frames, status.dropped_frames, status.discontinuities),
        (2, 0, 1)
    );
    let spans = events(&path);
    let AudioFileRecordingEvent::Frames { file_frame, read } = &spans[2] else {
        panic!("second span")
    };
    assert_eq!((*file_frame, read.source_frame), (1, 1));
    assert!(read.discontinuous);
}

#[test]
fn a_line_a_crash_cut_short_is_refused() {
    let event = AudioFileRecordingEvent::Finished {
        status: Default::default(),
    };
    let line = serde_json::to_string(&event).unwrap();
    assert_eq!(AudioFileRecordingEvent::parse(&line).unwrap(), event);
    for cut in ["", &line[..line.len() - 1], r#"{"event":"none"}"#] {
        assert!(
            matches!(AudioFileRecordingEvent::parse(cut), Err(AudioError::Decode(_))),
            "{cut}"
        );
    }
}
