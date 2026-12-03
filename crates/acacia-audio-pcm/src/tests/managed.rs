use super::*;
use crate::AudioPcmFormat;
use std::sync::Arc;

#[test]
fn a_file_recording_is_stored_under_the_id_it_returns() {
    let directory = tempfile::tempdir().unwrap();
    let (_tap, recording) = file_recording::start(
        &directory.path().join("take.wav"),
        AudioPcmFormat {
            sample_rate: 48_000,
            channels: 1,
        },
        Arc::new(acacia_audio_clock::DspClock::new(48_000)),
        file_recording::AudioFileRecordingOptions::default(),
        None,
    )
    .unwrap();
    let mut managed = ManagedSubscriptions::default();
    let id = managed.insert_file_recording(recording);
    let stored = managed.file_recordings.remove(&id).expect("the recording under its id");
    assert!(stored.into_inner().unwrap().finish().finished);
}
