use super::*;
use crate::test_allocation::measure_memory_operations;

#[test]
fn route_changes_and_overruns_keep_capture_open_and_mark_the_next_nonempty_block() {
    let (mut writer, mut reader) = capture_ring(32, 1, 48_000, Arc::new(DspClock::new(48_000)));
    let shared = writer.shared();
    writer.write(&[0.1, 0.2]);
    for kind in [
        cpal::ErrorKind::Xrun,
        cpal::ErrorKind::DeviceChanged,
        cpal::ErrorKind::RealtimeDenied,
    ] {
        handle_stream_error(
            &shared,
            cpal::Error::with_message(kind, "host notification"),
        );
        assert!(!shared.lost());
        assert!(shared.error().is_none());
    }
    let operations = measure_memory_operations(|| {
        writer.write(&[]);
        writer.write(&[0.3, 0.4]);
        writer.write(&[0.5, 0.6]);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let mut samples = [0.0; 8];
    assert!(!reader.pop_frames(&mut samples).discontinuous);
    let resumed = reader.pop_frames(&mut samples);
    assert!(resumed.discontinuous);
    assert_eq!(resumed.source_frame, 2);
    assert_eq!(
        resumed.dropped_frames, 0,
        "unknown host loss must not invent a count"
    );
    assert!(!reader.pop_frames(&mut samples).discontinuous);
    let diagnostics = reader.diagnostics();
    assert_eq!(diagnostics.overflows, 1);
    assert_eq!(diagnostics.overflow_frames, 0);
}

#[test]
fn invalidated_or_disconnected_input_still_reports_device_loss() {
    for kind in [
        cpal::ErrorKind::DeviceNotAvailable,
        cpal::ErrorKind::StreamInvalidated,
        cpal::ErrorKind::HostUnavailable,
    ] {
        let (writer, _) = capture_ring(8, 1, 48_000, Arc::new(DspClock::new(48_000)));
        let shared = writer.shared();
        handle_stream_error(&shared, cpal::Error::with_message(kind, "capture stopped"));
        assert!(shared.lost());
        assert!(shared.error().unwrap().contains("capture stopped"));
    }
}
