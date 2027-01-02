use super::*;
use acacia_audio_mixer::input::ring::capture_ring;
use acacia_audio_pcm::AudioTimestampSource;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

fn timestamp() -> CaptureTimestamp {
    CaptureTimestamp {
        host_time_nanos: 100,
        callback_delay_nanos: 0,
        source: AudioTimestampSource::Host,
    }
}

#[test]
fn server_route_notices_preserve_capture_and_reject_retired_ports() {
    let clock = Arc::new(acacia_audio_clock::DspClock::new(48_000));
    let (writer, mut reader) =
        capture_ring(32, 1, 48_000, clock.clone(), &acacia_audio_core::AudioMemory::default()).unwrap();
    let (wake, events) = crossbeam_channel::bounded(1);
    let port = CapturePort::new(writer, None, crate::session::Session::for_clock(&clock).clone(), wake).unwrap();
    let old = port.next_id();
    port.activate(old, port.session.device_epoch());
    port.write(old, &[0.25], timestamp());
    let moved = || cpal::Error::with_message(cpal::ErrorKind::DeviceChanged, "stream moved");
    port.error(old, moved());
    assert!(events.try_recv().is_ok());
    assert!(port.take_route_change());
    assert!(!port.take_route_change());
    assert!(port.accepts(old));
    port.write(old, &[0.5], timestamp());
    let mut pcm = [0.0; 2];
    assert_eq!(reader.pop_frames(&mut pcm).frames, 1);
    assert_eq!(pcm[0], 0.25);
    let next = reader.pop_frames(&mut pcm);
    assert_eq!(next.frames, 1);
    assert!(next.discontinuous);
    assert_eq!(pcm[0], 0.5);
    port.error(old, moved());
    port.retire(old);
    let replacement = port.next_id();
    port.activate(replacement, port.session.device_epoch());
    assert!(!port.take_route_change());
    port.error(replacement, moved());
    port.error(old, moved());
    assert!(port.take_route_change());
    port.error(replacement, moved());
    port.session.route_changed(false);
    assert!(!port.take_route_change());
    assert!(!port.shared.lost());
}

#[test]
fn a_new_hardware_format_keeps_capture_recording_subscriptions_and_monitoring_alive() {
    use super::super::convert::CaptureAdapter;
    use crate::{input::AudioInputSession, input::DeviceFormat};
    use acacia_audio_mixer::input::types::AudioInputFormat;
    let clock = Arc::new(acacia_audio_clock::DspClock::new(48_000));
    let (writer, reader) = capture_ring(
        4096,
        1,
        48_000,
        clock.clone(),
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let (wake, _) = crossbeam_channel::bounded(1);
    let port = CapturePort::new(writer, None, crate::session::Session::for_clock(&clock).clone(), wake).unwrap();
    let mut session = AudioInputSession::with_capture(
        reader,
        AudioInputFormat::default()
            .with_buffering(Default::default())
            .with_device_id("original")
            .with_device_name("Original input")
            .with_device_sample_rate(48_000)
            .with_device_channels(1)
            .with_capture_sample_rate(48_000)
            .with_capture_channels(1)
            .with_sample_rate(48_000)
            .with_channels(1),
    )
    .unwrap();
    let mut subscriber = session
        .subscribe_pcm(acacia_audio_pcm::AudioPcmOptions::default().with_capacity_frames(4096))
        .unwrap();
    let recording = session
        .start_recording(acacia_audio_pcm::recording::AudioRecordingOptions::default().with_max_frames(4096))
        .unwrap();
    let (producer, monitor) = acacia_audio_voice::voice::stream::streaming_voice_with_latency(48_000, 1, 100).unwrap();
    port.shared.install_monitor(producer);
    let old = port.next_id();
    port.activate(old, port.session.device_epoch());
    port.write(old, &[0.25; 1000], timestamp());
    port.retire(old);
    port.shared.report_discontinuity(false);
    let next = port.next_id();
    port.activate(next, port.session.device_epoch());
    let hardware = acacia_audio_pcm::AudioPcmFormat {
        sample_rate: 24_000,
        channels: 2,
    };
    let mut adapter = CaptureAdapter::new(hardware, port.format, None, None).unwrap();
    port.shared.set_device_format(DeviceFormat {
        buffering: Default::default(),
        id: "replacement".into(),
        name: "Replacement input".into(),
        sample_rate: 24_000,
        channels: 2,
    });
    let operations = measure_memory_operations(|| {
        adapter.push(&[1.0; 1024], timestamp(), |samples, stamp| {
            port.write(next, samples, stamp)
        });
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    let format = session.format().unwrap();
    assert_eq!((format.device_sample_rate, format.device_channels), (24_000, 2));
    assert_eq!(format.device_id, "replacement");
    assert_eq!((format.capture_sample_rate, format.capture_channels), (48_000, 1));
    assert_eq!((format.sample_rate, format.channels), (48_000, 1));
    let captured = session.position().captured;
    assert!(captured > 1600);
    assert_eq!(monitor.monitor().buffered_frames() as u64, captured);
    let mut block = [0.0; 4096];
    assert_eq!(session.read(&mut block).unwrap().frames, 1000);
    assert!(block[..1000].iter().all(|value| *value == 0.25));
    let resumed = session.read(&mut block).unwrap();
    assert!(resumed.discontinuous);
    assert_eq!(resumed.source_frame, 1000);
    assert!(!subscriber.status().finished);
    assert_eq!(subscriber.read(&mut block).unwrap().frames, 1000);
    assert!(subscriber.read(&mut block).unwrap().discontinuous);
    let recorded = recording.finish();
    assert_eq!(recorded.clip.sample_rate, 48_000);
    assert_eq!(recorded.clip.channels, 1);
    assert_eq!(recorded.clip.frames, captured);
    assert!(!port.shared.lost());
}

#[test]
fn reset_rejects_old_capture_even_if_the_owner_has_not_serviced_its_wakeup() {
    let clock = Arc::new(acacia_audio_clock::DspClock::new(48_000));
    let (writer, mut reader) =
        capture_ring(32, 1, 48_000, clock.clone(), &acacia_audio_core::AudioMemory::default()).unwrap();
    let (wake, _) = crossbeam_channel::bounded(1);
    let port = CapturePort::new(writer, None, crate::session::Session::for_clock(&clock).clone(), wake).unwrap();
    let old = port.next_id();
    port.activate(old, port.session.device_epoch());
    port.write(old, &[0.1, 0.2], timestamp());
    port.session.media_services_reset();
    let revision = port.session.begin_resume().unwrap().unwrap();
    port.session.complete_resume(revision, Ok(()));
    let operations = measure_memory_operations(|| port.write(old, &[0.3, 0.4], timestamp()));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(port.invalidated());
    assert!(!port.terminal());
    let next = port.next_id();
    port.activate(next, port.session.device_epoch());
    port.write(next, &[0.5, 0.6], timestamp());
    let mut samples = [0.0; 4];
    assert_eq!(reader.pop_frames(&mut samples).frames, 2);
    assert_eq!(&samples[..2], &[0.1, 0.2]);
    let resumed = reader.pop_frames(&mut samples);
    assert_eq!(resumed.frames, 2);
    assert!(resumed.discontinuous);
    assert_eq!(&samples[..2], &[0.5, 0.6]);
    assert!(!port.shared.lost());
}

#[test]
fn active_route_change_rejects_old_pcm_and_old_errors_before_the_owner_rebuilds() {
    let clock = Arc::new(acacia_audio_clock::DspClock::new(48_000));
    let (writer, mut reader) =
        capture_ring(32, 1, 48_000, clock.clone(), &acacia_audio_core::AudioMemory::default()).unwrap();
    let (wake, _) = crossbeam_channel::bounded(1);
    let port = CapturePort::new(writer, None, crate::session::Session::for_clock(&clock).clone(), wake).unwrap();
    let old = port.next_id();
    port.activate(old, port.session.device_epoch());
    port.write(old, &[0.1], timestamp());
    port.session.route_changed(false);
    assert!(!port.session.suspended());
    assert!(!port.accepts(old));
    port.write(old, &[0.2], timestamp());
    port.error(
        old,
        cpal::Error::with_message(cpal::ErrorKind::DeviceNotAvailable, "retired route"),
    );
    assert!(!port.terminal());
    assert!(port.take_error().is_none());
    port.retire(old);
    let next = port.next_id();
    port.shared.report_discontinuity(false);
    port.activate(next, port.session.device_epoch());
    port.write(next, &[0.3], timestamp());
    let mut samples = [0.0; 4];
    assert_eq!(reader.pop_frames(&mut samples).frames, 1);
    assert_eq!(samples[0], 0.1);
    let replacement = reader.pop_frames(&mut samples);
    assert!(replacement.discontinuous);
    assert_eq!(replacement.frames, 1);
    assert_eq!(samples[0], 0.3);
    assert!(!port.shared.lost());
}

#[test]
fn capture_failure_during_interruption_is_recoverable_but_live_unplug_is_terminal() {
    for interrupted in [false, true] {
        let clock = Arc::new(acacia_audio_clock::DspClock::new(48_000));
        let (writer, _) =
            capture_ring(32, 1, 48_000, clock.clone(), &acacia_audio_core::AudioMemory::default()).unwrap();
        let (wake, events) = crossbeam_channel::bounded(1);
        let port = CapturePort::new(writer, None, crate::session::Session::for_clock(&clock).clone(), wake).unwrap();
        let id = port.next_id();
        port.activate(id, port.session.device_epoch());
        if interrupted {
            port.session.interrupted(crate::AudioSessionReason::Interruption);
        }
        port.error(
            id,
            cpal::Error::with_message(cpal::ErrorKind::DeviceNotAvailable, "device stopped"),
        );
        assert_eq!(port.invalidated(), interrupted);
        assert_eq!(port.terminal(), !interrupted);
        assert!(events.try_recv().is_ok());
        assert!(!port.shared.lost());
    }
}

#[test]
fn replacement_keeps_pcm_positions_and_rejects_retired_callbacks_and_errors() {
    let clock = Arc::new(acacia_audio_clock::DspClock::new(48_000));
    let (writer, mut reader) =
        capture_ring(32, 1, 48_000, clock.clone(), &acacia_audio_core::AudioMemory::default()).unwrap();
    let (wake, events) = crossbeam_channel::bounded(1);
    let port = CapturePort::new(writer, None, crate::session::Session::for_clock(&clock).clone(), wake).unwrap();
    let mut subscriber = port
        .shared
        .attach_pcm(|format, clock| {
            acacia_audio_pcm::subscribe(
                format,
                clock,
                acacia_audio_pcm::AudioPcmOptions::default().with_capacity_frames(16),
                None,
            )
        })
        .unwrap();
    let recording = port
        .shared
        .attach_pcm(|format, _| {
            acacia_audio_pcm::recording::start(
                format,
                acacia_audio_pcm::recording::AudioRecordingOptions::default().with_max_frames(8),
                None,
                None,
            )
        })
        .unwrap();
    let (producer, consumer) = acacia_audio_voice::voice::stream::streaming_voice_with_latency(48_000, 1, 10).unwrap();
    port.shared.install_monitor(producer);
    let old = port.next_id();
    port.activate(old, port.session.device_epoch());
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
    port.activate(replacement, port.session.device_epoch());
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
    assert_eq!((reader.position().captured, reader.position().consumed), (4, 4));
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
    let acacia_audio_core::AudioClipData::Buffer(samples) = acacia_audio_core::engine::clip_data(&recorded.clip) else {
        panic!("buffered recording")
    };
    assert_eq!(&samples[..], &[0.1, 0.2, 0.5, 0.6]);
}

#[test]
fn callback_never_waits_for_a_replacement_and_marks_the_gap() {
    let clock = Arc::new(acacia_audio_clock::DspClock::new(48_000));
    let (writer, mut reader) =
        capture_ring(8, 1, 48_000, clock.clone(), &acacia_audio_core::AudioMemory::default()).unwrap();
    let (wake, _) = crossbeam_channel::bounded(1);
    let port = CapturePort::new(writer, None, crate::session::Session::for_clock(&clock).clone(), wake).unwrap();
    let id = port.next_id();
    port.activate(id, port.session.device_epoch());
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
    assert!(!port.shared.lost(), "only the owner publishes terminal loss");
    assert!(port.take_error().unwrap().contains("removed"));
}

#[test]
fn capture_port_budget_refusal_and_last_callback_owner_release() {
    let memory = acacia_audio_core::AudioMemory::default();
    let clock = Arc::new(acacia_audio_clock::DspClock::new(48_000));
    let (writer, reader) = capture_ring(32, 1, 48_000, clock.clone(), &memory).unwrap();
    let ring_bytes = memory.usage(None).reserved_bytes;
    memory
        .set_limit(Some(AudioMemoryCategory::Streams), ring_bytes)
        .unwrap();
    let (wake, _) = crossbeam_channel::bounded(1);
    assert!(matches!(
        CapturePort::new(writer, None, crate::session::Session::for_clock(&clock).clone(), wake),
        Err(AudioError::MemoryBudget {
            category: Some(AudioMemoryCategory::Streams),
            available: 0,
            ..
        })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, ring_bytes);
    drop(reader);
    assert_eq!(memory.usage(None).reserved_bytes, 0);

    memory.set_limit(Some(AudioMemoryCategory::Streams), u64::MAX).unwrap();
    let (writer, reader) = capture_ring(32, 1, 48_000, clock.clone(), &memory).unwrap();
    let (wake, _) = crossbeam_channel::bounded(1);
    let port = CapturePort::new(writer, None, crate::session::Session::for_clock(&clock).clone(), wake).unwrap();
    let callback = port.clone();
    let all_bytes = memory.usage(None).reserved_bytes;
    assert!(all_bytes > ring_bytes);
    drop(port);
    drop(reader);
    assert_eq!(memory.usage(None).reserved_bytes, all_bytes);
    drop(callback);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn retire_stops_only_the_matching_active_port() {
    let clock = Arc::new(acacia_audio_clock::DspClock::new(48_000));
    let (writer, mut reader) =
        capture_ring(32, 1, 48_000, clock.clone(), &acacia_audio_core::AudioMemory::default()).unwrap();
    let (wake, _) = crossbeam_channel::bounded(1);
    let port = CapturePort::new(writer, None, crate::session::Session::for_clock(&clock).clone(), wake).unwrap();

    let old = port.next_id();
    port.activate(old, port.session.device_epoch());
    assert!(port.accepts(old));
    port.retire(old);
    assert!(!port.accepts(old));
    port.write(old, &[0.25], timestamp());
    assert_eq!(reader.pop_frames(&mut [0.0; 2]).frames, 0);

    let replacement = port.next_id();
    port.activate(replacement, port.session.device_epoch());
    port.retire(old);
    assert!(port.accepts(replacement));
    port.write(replacement, &[0.5], timestamp());
    let mut samples = [0.0; 2];
    assert_eq!(reader.pop_frames(&mut samples).frames, 1);
    assert_eq!(samples[0], 0.5);
}
