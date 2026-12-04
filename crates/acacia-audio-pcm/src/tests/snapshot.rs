use super::*;

fn take(max_frames: u32) -> (Tap, recording::AudioRecording) {
    recording::start(
        AudioPcmFormat {
            sample_rate: 48_000,
            channels: 2,
        },
        recording::AudioRecordingOptions { max_frames },
        None,
        None,
    )
    .unwrap()
}

fn saved(tap: &Tap) -> Vec<u8> {
    let mut bytes = Vec::new();
    assert_eq!(tap.write_snapshot(&mut bytes).unwrap(), tap.snapshot_size().unwrap());
    bytes
}

#[test]
fn a_take_resumes_its_budget_from_a_snapshot() {
    let (mut tap, _original) = take(3);
    tap.analyze(&[0.1, 0.2, 0.3, 0.4], 2, 48_000, 0);
    let bytes = saved(&tap);
    let (mut restored, recording) = take(3);
    restored.restore_snapshot(&bytes).unwrap();
    restored.analyze(&[0.5, 0.6, 0.7, 0.8], 2, 48_000, 2);
    let status = recording.status();
    assert_eq!((status.frames, status.discontinuities), (1, 0));
    assert!(status.limit_reached && status.finished);
    let (mut reader, _subscription) = subscribe(
        AudioPcmFormat {
            sample_rate: 48_000,
            channels: 2,
        },
        Arc::new(DspClock::new(48_000)),
        AudioPcmOptions::default(),
        None,
    )
    .unwrap();
    assert!(reader.restore_snapshot(&bytes).is_err());
}
