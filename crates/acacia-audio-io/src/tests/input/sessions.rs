use acacia_audio_mixer::input::types::AudioInputOptions;

use super::*;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn attach(input: &mut AudioInput) -> (CaptureWriter, AudioInputSession) {
    let (writer, reader) = ring(16, 1, &clock(48_000));
    let session = AudioInputSession::new(
        SessionState::from_capture(None, reader, format(48_000, 1, 48_000, 1)).unwrap(),
        Arc::clone(&input.retired),
    );
    input.track(&session);
    (writer, session)
}

#[test]
fn failed_open_preserves_live_sessions_and_dropping_an_owner_closes_only_its_capture() {
    let mut input = AudioInput::new();
    let (mut writer, session) = attach(&mut input);
    let (_, other) = attach(&mut input);
    let weak = Arc::downgrade(&session.state);
    assert!(
        input
            .open(
                &AudioInputOptions {
                    channels: 65,
                    ..Default::default()
                },
                &AudioClock(clock(48_000)),
                &acacia_audio_core::AudioMemory::default()
            )
            .is_err()
    );
    assert!(session.is_capturing());
    drop(session);
    assert!(weak.upgrade().is_none());
    let operations = measure_memory_operations(|| writer.write(&[0.5; 4]));
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert!(other.is_capturing());
    drop(input);
    assert!(!other.is_capturing());
}

use crate::input::session::SessionState;
