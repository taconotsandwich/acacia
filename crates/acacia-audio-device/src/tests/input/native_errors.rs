use super::*;
use acacia_audio_mixer::clock::DspClock;
#[cfg(any(not(target_os = "ios"), any(test, feature = "test-support")))]
use acacia_audio_mixer::input::timestamp::AudioTimestampSource;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn interrupted_capture_keeps_its_ring_and_marks_resumed_pcm_once_without_allocation() {
    let clock = Arc::new(DspClock::new(48_000));
    let session = crate::session::Session::for_clock(&clock).clone();
    let (mut writer, mut reader) = capture_ring(
        32,
        1,
        48_000,
        clock,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut epoch = session.capture_epoch();
    let timestamp = CaptureTimestamp {
        host_time_nanos: 1_000,
        callback_delay_nanos: 0,
        source: AudioTimestampSource::Host,
    };
    write_capture_block(&mut writer, &session, &mut epoch, &[0.1, 0.2], timestamp);
    session.interrupted(crate::AudioSessionReason::Interruption);
    let operations = measure_memory_operations(|| {
        write_capture_block(&mut writer, &session, &mut epoch, &[0.3, 0.4], timestamp);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(session.interruption_ended(false).is_none());
    let revision = session.begin_resume().unwrap().unwrap();
    session.complete_resume(revision, Ok(()));
    let operations = measure_memory_operations(|| {
        write_capture_block(&mut writer, &session, &mut epoch, &[], timestamp);
        write_capture_block(&mut writer, &session, &mut epoch, &[0.5, 0.6], timestamp);
        write_capture_block(&mut writer, &session, &mut epoch, &[0.7, 0.8], timestamp);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let mut samples = [0.0; 4];
    assert!(!reader.pop_frames(&mut samples).discontinuous);
    assert_eq!(&samples[..2], &[0.1, 0.2]);
    let resumed = reader.pop_frames(&mut samples);
    assert!(resumed.discontinuous);
    assert_eq!(resumed.source_frame, 2);
    assert_eq!(&samples[..2], &[0.5, 0.6]);
    assert!(!reader.pop_frames(&mut samples).discontinuous);
    assert_eq!(&samples[..2], &[0.7, 0.8]);
    assert!(!reader.shared().lost());
    assert_eq!(
        reader.shared().discontinuity_epoch(),
        0,
        "resumption marks the ring without masquerading as another host gap"
    );
}

#[test]
fn route_changes_and_overruns_keep_capture_open_and_mark_the_next_nonempty_block() {
    let (mut writer, mut reader) = capture_ring(
        32,
        1,
        48_000,
        Arc::new(DspClock::new(48_000)),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let shared = writer.shared();
    writer.write(&[0.1, 0.2]);
    for kind in [
        cpal::ErrorKind::Xrun,
        cpal::ErrorKind::DeviceChanged,
        cpal::ErrorKind::RealtimeDenied,
    ] {
        handle_stream_notice(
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
    assert_eq!(shared.discontinuity_epoch(), 2);
}
