use super::*;
use acacia_audio_clock::DspClock;
use acacia_audio_core::{BusId, VoiceId};
use acacia_audio_mixer::command::AudioCommand;
use acacia_audio_mixer::command::VoiceStart;
use acacia_audio_mixer::mixer::reclaim::reclaim_channel;
use acacia_audio_mixer::pcm::recording::AudioRecordingOptions;
use acacia_audio_mixer::state::RuntimeAudioCommand;
use acacia_audio_mixer::voice::fade::Fade;
use acacia_audio_mixer::voice::monitor::PlaybackState;
use acacia_audio_mixer::voice::monitor::VoiceMonitor;
use acacia_audio_mixer::voice::source::VoiceSource;
use acacia_benchmark_support::counting_alloc::measure_memory_operations;

#[path = "mode.rs"]
mod mode;

#[path = "runtime.rs"]
mod runtime;

#[path = "activation.rs"]
mod activation;

#[path = "setup.rs"]
mod setup;

#[cfg(not(any(target_os = "ios", target_arch = "wasm32")))]
#[path = "latency.rs"]
mod latency;

#[cfg(any(target_os = "macos", target_os = "ios"))]
#[path = "phase.rs"]
mod phase;

#[test]
fn recoverable_notifications_do_not_kill_a_running_output() {
    for kind in [
        cpal::ErrorKind::Xrun,
        cpal::ErrorKind::RealtimeDenied,
        cpal::ErrorKind::DeviceChanged,
    ] {
        assert!(!requires_rebuild(kind));
    }
    for kind in [
        cpal::ErrorKind::DeviceNotAvailable,
        cpal::ErrorKind::StreamInvalidated,
        cpal::ErrorKind::HostUnavailable,
        cpal::ErrorKind::BackendError,
    ] {
        assert!(requires_rebuild(kind));
    }
}

#[test]
fn output_consumer_retains_storage_until_the_last_callback_owner_releases_it() {
    let (producer, consumer, _sender, control, _clock) = bridge();
    let memory = control.memory.clone();
    let category = Some(acacia_audio_core::AudioMemoryCategory::Streams);
    let bytes = memory.usage(category).reserved_bytes;
    assert!(bytes > size_of::<DeviceConsumer>() as u64);
    let callback = consumer.clone();
    drop(consumer);
    assert_eq!(memory.usage(category).reserved_bytes, bytes);
    drop(producer);
    assert!(memory.usage(category).reserved_bytes > 0);
    drop(callback);
    assert_eq!(memory.usage(category).reserved_bytes, 0);
}

fn bridge() -> (
    prepared::RenderProducer,
    Arc<DeviceConsumer>,
    RuntimeSender<RuntimeAudioCommand>,
    AudioRuntimeControl,
    Arc<DspClock>,
) {
    let config = AudioConfig {
        buffer_size: 8,
        physical_voices: 2,
        ..Default::default()
    };
    let (sender, receiver) = runtime_channel(32);
    let control = AudioRuntimeControl::new(Default::default());
    let (reclaim_tx, reclaim_rx) = reclaim_channel(2, &control.memory).unwrap();
    control.begin_generation();
    let diagnostics = AudioDiagnostics::default();
    let mixer =
        MixerEngine::new_realtime(&config, diagnostics.clone(), reclaim_tx, &control.memory)
            .unwrap();
    let (mut producer, consumer, clock) = prepared::RenderProducer::new(
        mixer,
        receiver,
        reclaim_rx,
        control.clone(),
        config.buffer_size as usize,
        8,
        1,
    )
    .unwrap();
    let consumer = DeviceConsumer::new(
        consumer,
        acacia_audio_mixer::pcm::AudioPcmFormat {
            sample_rate: 48_000,
            channels: 1,
        },
        diagnostics,
        crate::session::Session::for_clock(&clock).clone(),
        &control.memory,
    )
    .unwrap();
    producer.activate();
    (producer, consumer, sender, control, clock)
}

#[test]
fn route_changes_coalesce_without_stopping_pcm_or_allocating() {
    let (mut producer, consumer, _sender, _control, clock) = bridge();
    let mut adapter = convert::FormatAdapter::new(
        consumer.format,
        consumer.format,
        &consumer.mix_layout,
        &consumer.memory,
    )
    .unwrap();
    producer.pump();
    consumer.activate(
        50,
        crate::session::Session::for_clock(&clock).device_epoch(),
    );
    let memory = measure_memory_operations(|| {
        consumer.report_route_change(50);
        consumer.report_route_change(50);
        assert!(consumer.take_route_change());
        assert!(!consumer.take_route_change());
        assert_eq!(consumer.render(50, &mut adapter, &mut [0.0; 8]), 0);
    });
    assert_eq!((memory.allocations, memory.deallocations), (0, 0));
    assert_eq!(clock.current_samples(), 8);
}

#[test]
fn route_changes_from_retired_failed_or_suspended_outputs_are_discarded() {
    let (_producer, consumer, _sender, _control, clock) = bridge();
    consumer.activate(
        60,
        crate::session::Session::for_clock(&clock).device_epoch(),
    );
    consumer.report_route_change(60);
    consumer.activate(
        61,
        crate::session::Session::for_clock(&clock).device_epoch(),
    );
    assert!(!consumer.take_route_change());
    consumer.report_route_change(61);
    consumer.report_route_change(60);
    assert!(consumer.take_route_change());
    assert!(!consumer.take_route_change());
    consumer.report_route_change(61);
    consumer.report_error(61);
    assert!(!consumer.take_route_change());
    consumer.report_route_change(61);
    assert!(!consumer.take_route_change());
    consumer.activate(
        62,
        crate::session::Session::for_clock(&clock).device_epoch(),
    );
    consumer.report_route_change(62);
    consumer.begin_suspend();
    assert!(!consumer.take_route_change());
    consumer.report_route_change(62);
    consumer.resume_manual_suspend();
    assert!(!consumer.take_route_change());
    consumer.report_route_change(62);
    clock.set_manual_output(true);
    assert!(!consumer.take_route_change());
    clock.set_manual_output(false);
    assert!(!consumer.take_route_change());
}

#[test]
fn device_handoff_preserves_queued_audio_voice_state_bus_gain_and_recording() {
    let (mut producer, consumer, sender, control, clock) = bridge();
    let mut adapter = convert::FormatAdapter::new(
        consumer.format,
        consumer.format,
        &consumer.mix_layout,
        &consumer.memory,
    )
    .unwrap();
    let generation = control.current_generation();
    let monitor = VoiceMonitor::default();
    let (tap, recording) = acacia_audio_mixer::pcm::recording::start(
        consumer.format,
        AudioRecordingOptions { max_frames: 64 },
        None,
        None,
    )
    .unwrap();
    for command in [
        AudioCommand::SetBusVolume {
            bus: BusId(0),
            volume: 0.5,
            fade: Fade::NONE,
        },
        AudioCommand::SetBusAnalyzer {
            bus: BusId(0),
            slot: 3,
            analyzer: Some(Box::new(tap)),
        },
        AudioCommand::PlayVoice {
            voice_id: VoiceId(1),
            source: VoiceSource::Buffer,
            clip_data: (0..64).map(|sample| sample as f32 / 64.0).collect(),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart {
                monitor: Some(monitor.clone()),
                ..Default::default()
            },
        },
    ] {
        sender
            .try_send(RuntimeAudioCommand {
                generation,
                command,
            })
            .unwrap();
    }
    producer.pump();
    consumer.activate(
        10,
        crate::session::Session::for_clock(&clock).device_epoch(),
    );
    let mut first = [0.0; 3];
    consumer.render(10, &mut adapter, &mut first);
    assert_eq!(first, [0.0, 1.0 / 128.0, 2.0 / 128.0]);
    assert_eq!(clock.current_samples(), 3);

    let mut retired = [1.0; 5];
    let mut next = [0.0; 5];
    consumer.activate(
        11,
        crate::session::Session::for_clock(&clock).device_epoch(),
    );
    let operations = measure_memory_operations(|| {
        assert_eq!(consumer.render(10, &mut adapter, &mut retired), 0);
        assert_eq!(consumer.render(11, &mut adapter, &mut next), 0);
    });
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(retired, [0.0; 5]);
    assert_eq!(
        next,
        [
            3.0 / 128.0,
            4.0 / 128.0,
            5.0 / 128.0,
            6.0 / 128.0,
            7.0 / 128.0
        ]
    );
    assert_eq!(clock.current_samples(), 8);
    assert_eq!(control.current_generation(), generation);
    assert_eq!(monitor.read().state, PlaybackState::Playing);
    assert!(!recording.status().finished);
    producer.pump();
    let mut following = [0.0; 8];
    consumer.render(11, &mut adapter, &mut following);
    for (i, sample) in following.iter().enumerate() {
        assert_eq!(*sample, (i + 8) as f32 / 128.0);
    }
    assert_eq!(clock.current_samples(), 16);
    let recorded = recording.finish();
    let acacia_audio_core::AudioClipData::Buffer(samples) = recorded.clip.data else {
        panic!("recorded bus")
    };
    assert!(samples.len() >= 16);
    for (i, sample) in samples.iter().enumerate() {
        assert_eq!(*sample, i as f32 / 128.0);
    }
    consumer.report_error(10);
    assert_eq!(consumer.active.load(Ordering::Acquire) & 1, 0);
    consumer.report_error(11);
    assert_eq!(consumer.active.load(Ordering::Acquire) & 1, 1);
}

#[test]
fn device_callback_never_waits_for_activation_or_advances_an_inactive_clock() {
    let (mut producer, consumer, _sender, _control, clock) = bridge();
    let mut adapter = convert::FormatAdapter::new(
        consumer.format,
        consumer.format,
        &consumer.mix_layout,
        &consumer.memory,
    )
    .unwrap();
    producer.pump();
    consumer.activate(
        20,
        crate::session::Session::for_clock(&clock).device_epoch(),
    );
    let held = consumer.consumer.lock().unwrap();
    let mut output = [1.0; 8];
    let operations =
        measure_memory_operations(|| assert_eq!(consumer.render(20, &mut adapter, &mut output), 8));
    assert_eq!((operations.allocations, operations.deallocations), (0, 0));
    assert_eq!(output, [0.0; 8]);
    assert_eq!(clock.current_samples(), 0);
    drop(held);
    assert_eq!(consumer.render(20, &mut adapter, &mut output), 0);
    assert_eq!(clock.current_samples(), 8);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn failed_reset_or_rerouted_devices_cannot_consume_queued_pcm_before_replacement() {
    for failure in 0..3 {
        let (mut producer, consumer, _sender, _control, clock) = bridge();
        let mut adapter = convert::FormatAdapter::new(
            consumer.format,
            consumer.format,
            &consumer.mix_layout,
            &consumer.memory,
        )
        .unwrap();
        producer.pump();
        consumer.activate(
            40,
            crate::session::Session::for_clock(&clock).device_epoch(),
        );
        match failure {
            0 => consumer.report_error(40),
            1 => {
                crate::session::Session::for_clock(&clock).media_services_reset();
                let revision = crate::session::Session::for_clock(&clock)
                    .begin_resume()
                    .unwrap()
                    .unwrap();
                crate::session::Session::for_clock(&clock).complete_resume(revision, Ok(()));
            }
            _ => crate::session::Session::for_clock(&clock).route_changed(false),
        }
        assert!(consumer.has_error());
        let mut output = [1.0; 8];
        let operations = measure_memory_operations(|| {
            assert_eq!(consumer.render(40, &mut adapter, &mut output), 0);
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        assert_eq!(output, [0.0; 8]);
        assert_eq!(clock.current_samples(), 0);
        consumer.activate(
            41,
            crate::session::Session::for_clock(&clock).device_epoch(),
        );
        assert!(!consumer.has_error());
        consumer.render(41, &mut adapter, &mut output);
        assert_eq!(clock.current_samples(), 8);
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn larger_device_buffers_preserve_partial_blocks_without_growing_the_dsp_block() {
    let (mut producer, consumer, sender, control, clock) = bridge();
    sender
        .try_send(RuntimeAudioCommand {
            generation: control.current_generation(),
            command: AudioCommand::PlayVoice {
                voice_id: VoiceId(1),
                source: VoiceSource::Buffer,
                clip_data: (0..128).map(|value| value as f32).collect(),
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: VoiceStart::default(),
            },
        })
        .unwrap();
    let mut adapter = convert::FormatAdapter::new(
        consumer.format,
        consumer.format,
        &consumer.mix_layout,
        &consumer.memory,
    )
    .unwrap();
    producer.pump();
    consumer.activate(
        30,
        crate::session::Session::for_clock(&clock).device_epoch(),
    );
    consumer.render(30, &mut adapter, &mut [0.0; 3]);
    consumer.suspend();
    consumer.prepare_callback(&mut producer, 40).unwrap();
    consumer.activate(
        31,
        crate::session::Session::for_clock(&clock).device_epoch(),
    );
    for start in [3, 43] {
        let mut block = [0.0; 40];
        let operations = measure_memory_operations(|| {
            assert_eq!(consumer.render(31, &mut adapter, &mut block), 0)
        });
        assert_eq!((operations.allocations, operations.deallocations), (0, 0));
        for (index, sample) in block.iter().enumerate() {
            assert_eq!(*sample, (start + index) as f32);
        }
    }
    assert_eq!(clock.current_samples(), 83);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
#[ignore = "requires a real default output device"]
fn replacing_a_real_device_keeps_its_live_voice_and_failed_opens_keep_playing() {
    let config = AudioConfig {
        buffer_size: 256,
        physical_voices: 2,
        ..Default::default()
    };
    let control = AudioRuntimeControl::new(Default::default());
    let generation = control.begin_generation();
    let (mut stream, resources) =
        AudioOutputStream::open(&config, AudioDiagnostics::default(), control.clone(), None)
            .unwrap();
    let monitor = VoiceMonitor::default();
    resources
        .commands
        .try_send(RuntimeAudioCommand {
            generation,
            command: AudioCommand::PlayVoice {
                voice_id: VoiceId(1),
                source: VoiceSource::Buffer,
                clip_data: vec![0.0; 96_000].into(),
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: VoiceStart {
                    monitor: Some(monitor.clone()),
                    looping: true,
                    ..Default::default()
                },
            },
        })
        .unwrap();

    crate::workloads::wait::wait_until("the device never started its voice", None, || {
        (monitor.read().state == PlaybackState::Playing).then_some(())
    });
    for (cycle, rate) in [44_100, 96_000, 48_000].into_iter().enumerate() {
        let before = resources.clock.current_samples();
        let position = monitor.played_seconds();
        let requested = AudioConfig {
            sample_rate: rate,
            ..config.clone()
        };
        let spec = DeviceSpec::select(&requested, None).unwrap();
        assert_eq!(
            spec.format.sample_rate, rate,
            "hardware must support the requested test rate"
        );
        let format = stream.replace_device(&requested, spec).unwrap();
        assert_eq!(format.sample_rate, rate);
        assert_eq!(resources.clock.sample_rate(), 48_000);
        assert_eq!(stream.consumer.format.sample_rate, 48_000);

        crate::workloads::wait::wait_until(
            &format!("clock and voice did not advance after rate switch {cycle} ({rate} Hz)"),
            None,
            || {
                ((resources.clock.current_samples() > before)
                    && (monitor.played_seconds() > position))
                    .then_some(())
            },
        );
        assert_eq!(monitor.read().state, PlaybackState::Playing);
        assert_eq!(control.current_generation(), generation);
    }
    eprintln!(
        "format-switch diagnostics: {:?}",
        stream.consumer.diagnostics.snapshot()
    );
    let before = resources.clock.current_samples();
    let invalid = AudioConfig {
        output_device: Some("acacia-test:no-such-device".into()),
        ..config
    };
    assert!(stream.switch_device(&invalid).is_err());

    crate::workloads::wait::wait_until(
        "a rejected replacement stopped the active device",
        None,
        || (resources.clock.current_samples() > before).then_some(()),
    );
    assert_eq!(monitor.read().state, PlaybackState::Playing);
    let retired = stream.consumer.clone();
    let port = retired.active.load(Ordering::Acquire) >> 1;
    let mut adapter = convert::FormatAdapter::new(
        retired.format,
        retired.format,
        &retired.mix_layout,
        &retired.memory,
    )
    .unwrap();
    drop(stream);
    assert!(retired.manual_suspended.load(Ordering::Acquire));
    let stopped = resources.clock.current_samples();
    let mut output = vec![1.0; 512 * usize::from(retired.format.channels)];
    for _ in 0..16 {
        assert_eq!(retired.render(port, &mut adapter, &mut output), 0);
        assert!(output.iter().all(|sample| *sample == 0.0));
        assert_eq!(resources.clock.current_samples(), stopped);
    }
}
