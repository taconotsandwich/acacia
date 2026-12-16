use super::*;

#[test]
fn a_capture_snapshot_writes_every_byte_it_counts_and_restores_the_pause() {
    let layout = acacia_audio_core::AudioSpeakerLayout::stereo();
    let options = AudioCaptureOptions::default();
    let (tap, _consumer) = pair(&layout, 48_000, &options, 64, None).unwrap();
    tap.shared.paused.store(true, Ordering::Release);
    tap.shared.dropped_frames.store(5, Ordering::Relaxed);

    let mut bytes = Vec::new();
    let written = tap.write_snapshot(&mut bytes).unwrap();
    assert_eq!(written, bytes.len());
    assert_eq!(written, tap.snapshot_size().unwrap());

    let (mut restored, _restored_consumer) = pair(&layout, 48_000, &options, 64, None).unwrap();
    restored.restore_snapshot(&bytes).unwrap();
    assert!(restored.shared.paused.load(Ordering::Acquire));
    assert_eq!(restored.shared.dropped_frames.load(Ordering::Relaxed), 5);
}
