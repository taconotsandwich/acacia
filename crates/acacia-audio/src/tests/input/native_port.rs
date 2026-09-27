use super::*;
use crate::input::AudioTimestampSource;
use crate::input::ring::capture_ring;
use crate::test_allocation::measure_memory_operations;

fn timestamp() -> CaptureTimestamp {
    CaptureTimestamp {
        host_time_nanos: 100,
        callback_delay_nanos: 0,
        source: AudioTimestampSource::Host,
    }
}

#[test]
fn replacement_keeps_pcm_positions_and_rejects_retired_callbacks_and_errors() {
    let clock = Arc::new(crate::DspClock::new(48_000));
    let (writer, mut reader) = capture_ring(32, 1, 48_000, clock.clone());
    let (wake, events) = crossbeam_channel::bounded(1);
    let port = CapturePort::new(writer, clock.session.clone(), wake);
    let mut subscriber = port
        .shared
        .attach_pcm(|format, clock| {
            crate::pcm::subscribe(
                format,
                clock,
                crate::AudioPcmOptions {
                    capacity_frames: 16,
                },
            )
        })
        .unwrap();
    let recording = port
        .shared
        .attach_pcm(|format, _| {
            crate::pcm::recording::start(format, crate::AudioRecordingOptions { max_frames: 8 })
        })
        .unwrap();
    let (producer, consumer) =
        crate::voice::stream::streaming_voice_with_latency(48_000, 1, 10).unwrap();
    port.shared.install_monitor(producer);
    let old = port.next_id();
    port.activate(old);
    port.write(old, &[0.1, 0.2], timestamp());
    port.error(
        old,
        cpal::Error::with_message(cpal::ErrorKind::StreamInvalidated, "route invalidated"),
    );
    assert!(port.invalidated());
    assert!(!port.shared.lost());
    assert!(events.try_recv().is_ok());
    port.write(old, &[0.3], timestamp());
    port.retire(old);
    let replacement = port.next_id();
    port.shared.report_discontinuity(false);
    port.activate(replacement);
    let operations = measure_memory_operations(|| {
        port.write(old, &[0.4], timestamp());
        port.write(replacement, &[0.5, 0.6], timestamp());
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    port.error(
        old,
        cpal::Error::with_message(cpal::ErrorKind::DeviceNotAvailable, "old device stopped"),
    );
    assert!(!port.shared.lost());
    let mut samples = [0.0; 4];
    let first = reader.pop_frames(&mut samples);
    assert_eq!(first.frames, 2);
    assert!(!first.discontinuous);
    assert_eq!(&samples[..2], &[0.1, 0.2]);
    let next = reader.pop_frames(&mut samples);
    assert_eq!(next.source_frame, 2);
    assert_eq!(next.frames, 2);
    assert!(next.discontinuous);
    assert_eq!(&samples[..2], &[0.5, 0.6]);
    assert_eq!(
        (reader.position().captured, reader.position().consumed),
        (4, 4)
    );
    assert!(!subscriber.status().finished);
    assert_eq!(subscriber.read(&mut samples).unwrap().frames, 2);
    assert_eq!(&samples[..2], &[0.1, 0.2]);
    assert!(subscriber.read(&mut samples).unwrap().discontinuous);
    assert_eq!(&samples[..2], &[0.5, 0.6]);
    assert_eq!(consumer.monitor().buffered_frames(), 4);
    assert_eq!(port.shared.take_monitor().unwrap().buffered_frames(), 4);
    port.shared.finish_subscriptions();
    let recorded = recording.finish();
    assert_eq!(recorded.clip.frames, 4);
    let crate::AudioClipData::Buffer(samples) = recorded.clip.data else {
        panic!("buffered recording")
    };
    assert_eq!(&*samples, &[0.1, 0.2, 0.5, 0.6]);
}

#[test]
fn callback_never_waits_for_a_replacement_and_marks_the_gap() {
    let clock = Arc::new(crate::DspClock::new(48_000));
    let (writer, mut reader) = capture_ring(8, 1, 48_000, clock.clone());
    let (wake, _) = crossbeam_channel::bounded(1);
    let port = CapturePort::new(writer, clock.session.clone(), wake);
    let id = port.next_id();
    port.activate(id);
    let guard = port.writer.lock().unwrap();
    let operations = measure_memory_operations(|| port.write(id, &[0.1], timestamp()));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    drop(guard);
    port.write(id, &[0.2], timestamp());
    assert!(reader.pop_frames(&mut [0.0; 1]).discontinuous);
    assert_eq!(reader.diagnostics().overflows, 1);
    port.error(
        id,
        cpal::Error::with_message(cpal::ErrorKind::DeviceNotAvailable, "removed"),
    );
    assert!(port.terminal());
    assert!(
        !port.shared.lost(),
        "only the owner publishes terminal loss"
    );
    assert!(port.take_error().unwrap().contains("removed"));
}
