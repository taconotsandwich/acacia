use super::*;

#[test]
fn file_recording_checkpoint_exposes_only_the_flushed_audio_and_timing_prefix() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("checkpoint.wav");
    let format = AudioPcmFormat {
        sample_rate: 48_000,
        channels: 1,
    };
    let mut prepared =
        Prepared::new(&path, format, AudioFileRecordingOptions::default(), None).unwrap();
    write_samples(
        &mut prepared.writer,
        &[0.25; 4],
        crate::AudioCaptureFormat::Float32,
        &[0],
    )
    .unwrap();
    prepared
        .event(&Event::Frames {
            file_frame: 0,
            read: crate::AudioPcmRead {
                frames: 4,
                dsp_sample_rate: 48_000,
                ..Default::default()
            },
        })
        .unwrap();
    prepared.checkpoint().unwrap();
    write_samples(
        &mut prepared.writer,
        &[0.5; 4],
        crate::AudioCaptureFormat::Float32,
        &[0],
    )
    .unwrap();
    assert_eq!(hound::WavReader::open(&path).unwrap().duration(), 4);
    let journal =
        std::fs::read_to_string(super::super::AudioFileRecording::timing_path(&path)).unwrap();
    assert_eq!(journal.lines().count(), 2);
    let last = serde_json::from_str::<Event>(journal.lines().last().unwrap()).unwrap();
    assert!(matches!(last, Event::Frames { read, .. } if read.frames == 4));
}

#[test]
fn file_recording_journal_finalize_failure_is_reported_and_audio_is_closed() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("journal-failure.wav");
    let format = AudioPcmFormat {
        sample_rate: 48_000,
        channels: 1,
    };
    let options = AudioFileRecordingOptions::default();
    let mut prepared = Prepared::new(&path, format, options, None).unwrap();
    // A read-only file accepts buffered bytes but rejects the final flush.
    prepared.journal =
        BufWriter::new(File::open(super::super::AudioFileRecording::timing_path(&path)).unwrap());
    let (mut tap, subscription) = crate::pcm::subscribe(
        format,
        std::sync::Arc::new(acacia_audio_clock::DspClock::new(48_000)),
        crate::AudioPcmOptions::default(),
        None,
    )
    .unwrap();
    tap.write_stamped(&[0.25], crate::AudioPcmRead::default());
    drop(tap);
    let shared = Shared::default();
    prepared.run(subscription, options, &shared);
    let status = shared.status.lock().unwrap();
    assert!(status.finished && status.error.is_some());
    assert_eq!(status.frames, 1);
    assert_eq!(hound::WavReader::open(path).unwrap().duration(), 1);
}
