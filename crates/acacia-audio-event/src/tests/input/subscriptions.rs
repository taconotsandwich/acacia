#[cfg(feature = "ffi")]
use acacia_audio_device::AudioInput;
use acacia_audio_device::AudioInputSession;
use acacia_audio_mixer::input::timestamp::AudioTimestampSource;

use super::*;
use acacia_audio_mixer::input::timestamp::CaptureTimestamp;
use acacia_audio_mixer::pcm::AudioPcmOptions;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[test]
fn input_recording_needs_no_pump_and_keeps_native_pcm_despite_main_reader_overflow() {
    let (mut writer, reader) = ring(1, 2, &clock(24_000));
    let mut session =
        AudioInputSession::with_capture(reader, format(24_000, 2, 48_000, 1)).unwrap();
    let recording = session
        .start_recording(acacia_audio_mixer::pcm::recording::AudioRecordingOptions {
            max_frames: 8,
        })
        .unwrap();
    let operations = measure_memory_operations(|| {
        writer.write(&[0.1, 0.2, 0.3, 0.4]);
        writer.write(&[0.5, 0.6]);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    session.stop();
    assert!(recording.status().finished);
    let recorded = recording.finish();
    assert_eq!(
        (
            recorded.clip.sample_rate,
            recorded.clip.channels,
            recorded.clip.frames
        ),
        (24_000, 2, 3)
    );
    assert_eq!(recorded.status.dropped_frames, 0);
    let acacia_audio_core::AudioClipData::Buffer(samples) = recorded.clip.data else {
        panic!("buffered take")
    };
    assert_eq!(&*samples, [0.1, 0.2, 0.3, 0.4, 0.5, 0.6]);
}

#[test]
fn input_subscribers_keep_native_frames_and_timestamps_without_consuming_the_main_reader() {
    let clock = clock(48_000);
    clock.advance(9000);
    let (mut writer, reader) = ring(4, 2, &clock);
    let mut session =
        AudioInputSession::with_capture(reader, format(48_000, 2, 48_000, 2)).unwrap();
    writer.write(&[0.0; 8]);
    let mut small = session
        .subscribe_pcm(AudioPcmOptions { capacity_frames: 2 })
        .unwrap();
    let mut large = session
        .subscribe_pcm(AudioPcmOptions { capacity_frames: 8 })
        .unwrap();
    let time = CaptureTimestamp {
        host_time_nanos: 1_000_000_000,
        callback_delay_nanos: 1_000_000,
        source: AudioTimestampSource::Host,
    };
    writer.write_at(&[0.25; 8], time);
    assert_eq!(session.diagnostics().overflow_frames, 4);
    assert_eq!(small.status().dropped_frames, 2);
    assert_eq!(large.status().dropped_frames, 0);
    let mut samples = [0.0; 8];
    let read = large.read(&mut samples).unwrap();
    assert_eq!(samples, [0.25; 8]);
    assert_eq!(
        (read.frames, read.source_frame, read.dsp_sample),
        (4, 4, 8952)
    );
    assert_eq!(read.host_time_nanos, time.host_time_nanos);
    assert_eq!(read.timestamp_source, AudioTimestampSource::Host);
    assert!(!read.discontinuous);
    assert_eq!(read.dropped_frames, 0);
    assert_eq!(session.read(&mut samples).unwrap().frames, 4);
    assert_eq!(samples, [0.0; 8]);
    assert_eq!(small.read(&mut samples).unwrap().frames, 2);
    writer.write(&[0.75; 8]);
    let gap = small.read(&mut samples).unwrap();
    assert_eq!((gap.source_frame, gap.dropped_frames), (8, 2));
    assert!(gap.discontinuous);
    drop(small);
    session.stop();
    assert!(large.status().finished);
    assert_eq!(large.read(&mut samples).unwrap().frames, 4);
    assert_eq!(samples, [0.75; 8]);
    assert!(session.subscribe_pcm(AudioPcmOptions::default()).is_err());
}

#[test]
fn subscriber_format_is_native_even_when_the_main_reader_converts() {
    let (mut writer, reader) = ring(256, 2, &clock(24_000));
    let session = AudioInputSession::with_capture(reader, format(24_000, 2, 48_000, 1)).unwrap();
    let mut subscriber = session.subscribe_pcm(AudioPcmOptions::default()).unwrap();
    assert_eq!(
        subscriber.format(),
        acacia_audio_mixer::pcm::AudioPcmFormat {
            sample_rate: 24_000,
            channels: 2
        }
    );
    writer.write(&[0.2, 0.7]);
    let mut out = [0.0; 2];
    assert_eq!(subscriber.read(&mut out).unwrap().frames, 1);
    assert_eq!(out, [0.2, 0.7]);
    drop(writer);
    assert!(subscriber.status().finished);
}

#[test]
fn retirement_backpressure_delays_installation_without_callback_allocations_or_frees() {
    let (mut writer, reader) = ring(32, 1, &clock(48_000));
    let mut session =
        AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let old: Vec<_> = (0..8)
        .map(|_| session.subscribe_pcm(AudioPcmOptions::default()).unwrap())
        .collect();
    assert!(session.subscribe_pcm(AudioPcmOptions::default()).is_err());
    writer.write(&[0.0; 4]);
    for reader in &old {
        reader.stop();
    }
    let mut new: Vec<_> = (0..8)
        .map(|_| session.subscribe_pcm(AudioPcmOptions::default()).unwrap())
        .collect();
    let operations = measure_memory_operations(|| writer.write(&[1.0; 4]));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert!(
        new.iter()
            .all(|reader| reader.status().available_frames == 0)
    );
    session.read(&mut [0.0; 4]).unwrap();
    let operations = measure_memory_operations(|| writer.write(&[0.5; 4]));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    for reader in &mut new {
        let mut out = [0.0; 4];
        let stamp = reader.read(&mut out).unwrap();
        assert_eq!(out, [0.5; 4]);
        assert_eq!(stamp.source_frame, 8);
        assert!(!stamp.discontinuous);
    }
}

#[test]
fn stopped_and_pending_subscriptions_finish_on_capture_loss_or_shutdown() {
    let (mut writer, reader) = ring(32, 1, &clock(48_000));
    let mut session =
        AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let installed = session.subscribe_pcm(AudioPcmOptions::default()).unwrap();
    writer.write(&[1.0; 4]);
    let pending = session.subscribe_pcm(AudioPcmOptions::default()).unwrap();
    writer.shared().report_lost("disconnected".into());
    assert!(session.read(&mut [0.0; 4]).is_err());
    assert!(installed.status().finished);
    assert!(pending.status().finished);
    let (writer, reader) = ring(32, 1, &clock(48_000));
    let session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let pending = session.subscribe_pcm(AudioPcmOptions::default()).unwrap();
    drop(writer);
    assert!(pending.status().finished);
    assert!(session.subscribe_pcm(AudioPcmOptions::default()).is_err());
}

#[cfg(feature = "ffi")]
#[test]
fn managed_input_subscriptions_read_independently_through_the_common_abi() {
    use acacia_scripting_core::abi::Out;
    use acacia_scripting_core::ffi::world_ptr::enter_world;
    use acacia_scripting_core::{FfiAudioPcmRead, StatusCode};
    let (mut writer, reader) = ring(32, 1, &clock(48_000));
    let session = AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
    let mut input = AudioInput::new();
    let session_id = input.retain_managed(session);
    let mut world = acacia_ecs::World::new();
    world.insert_resource(input);
    world.insert_resource(acacia_audio_device::pcm::ManagedSubscriptions::default());
    let mut out = [0.0; 4];
    let mut info = FfiAudioPcmRead {
        source_frame: 0,
        host_time_nanos: 0,
        dsp_sample: 0,
        dropped_frames: 0,
        frames: 0,
        dsp_sample_rate: 0,
        discontinuous: 0,
        timestamp_source: 0,
    };
    enter_world(&mut world, |_| {
        let mut id = 0;
        assert_eq!(
            acacia_audio_device::ffi::pcm::acacia_audio_input_subscribe_pcm(
                session_id.0,
                8,
                Out::from(&mut id)
            ),
            StatusCode::Ok
        );
        writer.write(&[0.5; 4]);
        assert_eq!(
            // SAFETY: `out` is writable for the 4 floats passed with it.
            unsafe {
                acacia_audio_device::ffi::pcm::acacia_audio_pcm_read(
                    id,
                    out.as_mut_ptr(),
                    4,
                    Out::from(&mut info),
                )
            },
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_device::ffi::input::acacia_audio_input_stop(session_id.0),
            StatusCode::Ok
        );
        assert_eq!(
            acacia_audio_device::ffi::pcm::acacia_audio_pcm_release(id),
            StatusCode::Ok
        );
    })
    .expect("no world is bound");
    assert_eq!(out, [0.5; 4]);
    assert_eq!(info.frames, 4);
}

#[test]
fn registration_racing_source_shutdown_never_leaves_an_unfinished_reader() {
    for _ in 0..32 {
        let (writer, reader) = ring(32, 1, &clock(48_000));
        let session =
            AudioInputSession::with_capture(reader, format(48_000, 1, 48_000, 1)).unwrap();
        let shutdown = std::thread::spawn(move || drop(writer));
        let subscriber = session.subscribe_pcm(AudioPcmOptions { capacity_frames: 4 });
        shutdown.join().unwrap();
        if let Ok(reader) = subscriber {
            assert!(reader.status().finished);
        }
    }
}
