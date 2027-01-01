use super::*;
use acacia_audio_core::engine::RawId as _;
use acacia_audio_mixer::state::RuntimeAudioCommand;
use acacia_audio_spatial::spatial::listeners::ListenerSet;

#[test]
fn requested_buffer_size_uses_and_clamps_reported_range() {
    let supported = cpal::SupportedBufferSize::Range { min: 128, max: 1024 };

    assert_eq!(
        requested_stream_buffer_size(512, supported),
        cpal::BufferSize::Fixed(512)
    );
    assert_eq!(requested_stream_buffer_size(0, supported), cpal::BufferSize::Fixed(128));
    assert_eq!(
        requested_stream_buffer_size(4096, supported),
        cpal::BufferSize::Fixed(1024)
    );
}

#[test]
fn requested_buffer_size_honors_jack_singleton_range() {
    assert_eq!(
        requested_stream_buffer_size(512, cpal::SupportedBufferSize::Range { min: 1024, max: 1024 },),
        cpal::BufferSize::Fixed(1024)
    );
}

#[test]
fn requested_buffer_size_optimistically_uses_fixed_when_unknown() {
    assert_eq!(
        requested_stream_buffer_size(0, cpal::SupportedBufferSize::Unknown),
        cpal::BufferSize::Fixed(1)
    );
    assert_eq!(
        requested_stream_buffer_size(512, cpal::SupportedBufferSize::Unknown),
        cpal::BufferSize::Fixed(512)
    );
}

#[test]
fn requested_f32_sample_rate_prefers_the_default_channel_count() {
    let default =
        cpal::SupportedStreamConfig::new(2, 48_000, cpal::SupportedBufferSize::Unknown, cpal::SampleFormat::F32);
    let supported = [
        cpal::SupportedStreamConfigRange::new(
            2,
            44_100,
            44_100,
            cpal::SupportedBufferSize::Unknown,
            cpal::SampleFormat::I16,
        ),
        cpal::SupportedStreamConfigRange::new(
            1,
            44_100,
            44_100,
            cpal::SupportedBufferSize::Range { min: 64, max: 512 },
            cpal::SampleFormat::F32,
        ),
        cpal::SupportedStreamConfigRange::new(
            2,
            44_100,
            48_000,
            cpal::SupportedBufferSize::Range { min: 128, max: 1024 },
            cpal::SampleFormat::F32,
        ),
    ];

    let selected =
        select_stream_config(44_100, default, &supported).expect("an advertised f32 configuration should be selected");

    assert_eq!(selected.sample_rate(), 44_100);
    assert_eq!(selected.channels(), 2);
    assert_eq!(
        *selected.buffer_size(),
        cpal::SupportedBufferSize::Range { min: 128, max: 1024 }
    );
}

#[test]
fn unsupported_requested_sample_rate_uses_the_f32_device_default() {
    let default =
        cpal::SupportedStreamConfig::new(2, 48_000, cpal::SupportedBufferSize::Unknown, cpal::SampleFormat::F32);
    let supported = [cpal::SupportedStreamConfigRange::new(
        2,
        48_000,
        48_000,
        cpal::SupportedBufferSize::Unknown,
        cpal::SampleFormat::F32,
    )];

    for requested_sample_rate in [44_100, 96_000] {
        assert_eq!(
            select_stream_config(requested_sample_rate, default, &supported),
            Some(default)
        );
    }
}

#[test]
fn non_f32_device_default_falls_back_to_f32_at_the_default_rate() {
    let default =
        cpal::SupportedStreamConfig::new(2, 48_000, cpal::SupportedBufferSize::Unknown, cpal::SampleFormat::I16);
    let supported = [cpal::SupportedStreamConfigRange::new(
        2,
        44_100,
        48_000,
        cpal::SupportedBufferSize::Unknown,
        cpal::SampleFormat::F32,
    )];

    let selected = select_stream_config(96_000, default, &supported)
        .expect("the f32 configuration at the default rate should be selected");

    assert_eq!(selected.sample_rate(), default.sample_rate());
    assert_eq!(selected.sample_format(), cpal::SampleFormat::F32);
}

#[test]
fn selection_fails_when_the_device_reports_only_dsd() {
    let default =
        cpal::SupportedStreamConfig::new(2, 48_000, cpal::SupportedBufferSize::Unknown, cpal::SampleFormat::DsdU8);
    let supported = [cpal::SupportedStreamConfigRange::new(
        2,
        44_100,
        48_000,
        cpal::SupportedBufferSize::Unknown,
        cpal::SampleFormat::DsdU8,
    )];

    assert_eq!(select_stream_config(44_100, default, &supported), None);
}

#[test]
fn only_unsupported_config_retries_with_default() {
    assert!(should_retry_with_default(&cpal::Error::new(
        cpal::ErrorKind::UnsupportedConfig
    )));
    assert!(!should_retry_with_default(&cpal::Error::new(
        cpal::ErrorKind::DeviceBusy
    )));
}

#[test]
fn warm_callback_capacity_is_exact_for_fixed_and_capped_for_default() {
    let unbounded = cpal::SupportedBufferSize::Range { min: 1, max: u32::MAX };
    assert_eq!(warm_callback_frames(cpal::BufferSize::Fixed(8192), unbounded), 8192);
    assert_eq!(
        warm_callback_frames(cpal::BufferSize::Default, unbounded),
        FALLBACK_MAX_CALLBACK_FRAMES
    );
    assert_eq!(
        warm_callback_frames(cpal::BufferSize::Default, cpal::SupportedBufferSize::Unknown,),
        FALLBACK_MAX_CALLBACK_FRAMES
    );
}

fn buffered_play_command(
    voice_id: acacia_audio_core::AudioVoiceId,
    samples: std::sync::Arc<[f32]>,
    start_at: Option<u64>,
) -> acacia_audio_mixer::command::AudioCommand {
    acacia_audio_mixer::command::AudioCommand::PlayVoice {
        voice_id,
        source: acacia_audio_voice::voice::source::VoiceSource::Buffer,
        clip_data: samples,
        clip_sample_rate: 48_000,
        clip_channels: 1,
        start: acacia_audio_mixer::command::VoiceStart {
            start_at: start_at.map(Into::into),
            ..acacia_audio_mixer::command::VoiceStart::default()
        },
    }
}

#[test]
fn retiring_a_runtime_generation_clears_active_and_scheduled_voices() {
    let config = AudioMixerSettings {
        physical_voices: 2,
        ..AudioMixerSettings::default()
    };
    let mut mixer = MixerEngine::new_from_config(&config);
    let (command_tx, mut command_rx) = runtime_channel(2);
    let runtime_control = AudioRuntimeControl::new(Default::default());
    let generation = runtime_control.begin_generation();
    command_tx
        .try_send(RuntimeAudioCommand {
            generation,
            command: buffered_play_command(
                acacia_audio_core::AudioVoiceId::from_raw(1),
                std::sync::Arc::from([0.25]),
                None,
            ),
        })
        .unwrap();
    command_tx
        .try_send(RuntimeAudioCommand {
            generation,
            command: buffered_play_command(
                acacia_audio_core::AudioVoiceId::from_raw(2),
                std::sync::Arc::from([0.5]),
                Some(10_000),
            ),
        })
        .unwrap();
    let mut active_generation = 0;
    let mut pending_command = None;
    drain_runtime_commands(
        &mut mixer,
        &mut command_rx,
        &runtime_control,
        &mut active_generation,
        &mut pending_command,
    );
    assert_eq!(mixer.active_voices.len(), 1);
    assert_eq!(mixer.scheduled_voices.len(), 1);
    mixer.master_volume = 0.25;
    mixer.speed_of_sound = 123.0;
    mixer
        .listeners
        .set(
            0,
            Some(acacia_audio_spatial::spatial::listeners::AudioListener {
                position: glam::Vec3::ONE,
                ..Default::default()
            }),
        )
        .unwrap();
    mixer.clock.set_paused(true);
    mixer.graph.buses[0].volume = 0.5;
    mixer.graph.buses[0].muted = true;
    mixer.graph.buses[0].paused = true;

    runtime_control.retire(generation);
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        drain_runtime_commands(
            &mut mixer,
            &mut command_rx,
            &runtime_control,
            &mut active_generation,
            &mut pending_command,
        );
    });

    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert!(mixer.active_voices.is_empty());
    assert!(mixer.scheduled_voices.is_empty());
    assert_eq!(mixer.master_volume, 1.0);
    assert_eq!(mixer.speed_of_sound, config.speed_of_sound);
    assert_eq!(mixer.listeners, ListenerSet::default());
    assert!(!mixer.clock.is_paused());
    assert_eq!(mixer.graph.buses[0].volume, 1.0);
    assert!(!mixer.graph.buses[0].muted);
    assert!(!mixer.graph.buses[0].paused);
    mixer.drain_reclaims();
}

#[test]
fn stale_commands_are_reclaimed_while_new_generation_commands_apply() {
    let config = AudioMixerSettings::default();
    let mut mixer = MixerEngine::new_from_config(&config);
    let (command_tx, mut command_rx) = runtime_channel(3);
    let runtime_control = AudioRuntimeControl::new(Default::default());
    let old_generation = runtime_control.begin_generation();
    runtime_control.retire(old_generation);
    let new_generation = runtime_control.begin_generation();
    let stale_samples: std::sync::Arc<[f32]> = std::sync::Arc::from([0.25]);
    let stale_samples_weak = std::sync::Arc::downgrade(&stale_samples);
    command_tx
        .try_send(RuntimeAudioCommand {
            generation: old_generation,
            command: buffered_play_command(acacia_audio_core::AudioVoiceId::from_raw(1), stale_samples, None),
        })
        .unwrap();
    command_tx
        .try_send(RuntimeAudioCommand {
            generation: new_generation,
            command: buffered_play_command(
                acacia_audio_core::AudioVoiceId::from_raw(2),
                std::sync::Arc::from([0.5]),
                None,
            ),
        })
        .unwrap();
    command_tx
        .try_send(RuntimeAudioCommand {
            generation: old_generation,
            command: acacia_audio_mixer::command::AudioCommand::StopVoice {
                voice_id: acacia_audio_core::AudioVoiceId::from_raw(2),
                fade: acacia_audio_clock::AudioFade::IMMEDIATE,
            },
        })
        .unwrap();
    let mut active_generation = 0;
    let mut pending_command = None;

    drain_runtime_commands(
        &mut mixer,
        &mut command_rx,
        &runtime_control,
        &mut active_generation,
        &mut pending_command,
    );

    assert!(
        !mixer
            .active_voices
            .contains_key(&acacia_audio_core::AudioVoiceId::from_raw(1))
    );
    assert!(
        mixer
            .active_voices
            .contains_key(&acacia_audio_core::AudioVoiceId::from_raw(2))
    );
    assert!(stale_samples_weak.upgrade().is_some());
    mixer.drain_reclaims();
    assert!(stale_samples_weak.upgrade().is_none());
}

/// The live graph a runtime update installs, built for `resources`.
fn reset_graph(
    config: &AudioMixerSettings,
    resources: &acacia_audio_mixer::mixer::control::RenderResources,
    memory: &acacia_audio_core::AudioMemory,
) -> Box<acacia_audio_mixer::mixer::graph::BusGraph> {
    let mut config = acacia_audio_mixer::mixer::graph::config::PreparedConfig::new(config, memory).unwrap();
    config.set_sample_rate(resources.sample_rate);
    let mut graph =
        acacia_audio_mixer::mixer::graph::BusGraph::from_config(&config, &resources.limits, memory).unwrap();
    assert_eq!(graph.buses.len(), resources.meters.len());
    for (bus, meter) in graph.buses.iter_mut().zip(resources.meters.iter()) {
        bus.meter = std::sync::Arc::clone(meter);
    }
    graph
}

#[test]
fn a_new_play_session_gets_capacity_and_retires_its_old_queue_off_callback() {
    let config = AudioMixerSettings::default();
    let control = AudioRuntimeControl::new(Default::default());
    let mut active = control.begin_generation();
    let (old_sender, mut receiver) = runtime_channel(1);
    let samples: std::sync::Arc<[f32]> = std::sync::Arc::from([0.25]);
    let weak = std::sync::Arc::downgrade(&samples);
    let monitor = acacia_audio_voice::voice::monitor::AudioVoiceMonitor::default();
    old_sender
        .try_send(RuntimeAudioCommand {
            generation: active,
            command: acacia_audio_mixer::command::AudioCommand::PlayVoice {
                voice_id: acacia_audio_core::AudioVoiceId::from_raw(1),
                source: acacia_audio_voice::voice::source::VoiceSource::Buffer,
                clip_data: samples,
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: acacia_audio_mixer::command::VoiceStart {
                    monitor: Some(monitor.clone()),
                    ..Default::default()
                },
            },
        })
        .unwrap();
    let mut mixer = MixerEngine::new_from_config(&config);
    let generation = control.begin_generation();
    let (new_sender, next_receiver) = runtime_channel(1);
    new_sender
        .try_send(RuntimeAudioCommand {
            generation,
            command: acacia_audio_mixer::command::AudioCommand::SetMasterVolume { volume: 0.5 },
        })
        .unwrap();
    let graph = reset_graph(
        &config,
        &mixer.render_resources().unwrap(),
        &acacia_audio_core::AudioMemory::default(),
    );
    control.updates.publish(generation, next_receiver, graph);
    let mut pending = None;
    let operations = acacia_benchmark_support::counting_alloc::measure_memory_operations(|| {
        drain_runtime_commands(&mut mixer, &mut receiver, &control, &mut active, &mut pending);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(active, generation);
    assert_eq!(mixer.master_volume, 0.5);
    assert!(mixer.active_voices.is_empty());
    assert!(weak.upgrade().is_some());
    mixer.drain_reclaims();
    assert!(weak.upgrade().is_none());
    assert_eq!(monitor.read().state, acacia_audio_core::AudioRenderState::Stopped);
}

#[test]
fn native_output_reports_autoplay_resumed_from_open() {
    // Native streams start inside `open`, so the flag the web gesture
    // listener sets is already true when the handle is constructed.
    assert!(autoplay_resumed_at_open());

    // The stream and resource share the same atomic without retaining CPAL
    // handles inside the ECS world.
    fn flag(stream: &AudioOutputStream) -> &AtomicBool {
        &stream.web_autoplay_resumed
    }
    let read: fn(&AudioOutputStream) -> bool = AudioOutputStream::web_autoplay_resumed;
    let _ = (flag, read);
}

#[test]
fn a_stalled_reclaim_worker_backpressures_commands_without_callback_frees() {
    use acacia_benchmark_support::counting_alloc::measure_memory_operations;

    let config = AudioMixerSettings {
        physical_voices: 1,
        virtual_voices: 1,
        ..AudioMixerSettings::default()
    };
    let mut mixer = MixerEngine::new_from_config(&config);
    let (sender, mut receiver) = runtime_channel(200);
    let control = AudioRuntimeControl::new(Default::default());
    let generation = control.begin_generation();
    for _ in 0..200 {
        sender
            .try_send(RuntimeAudioCommand {
                generation,
                command: buffered_play_command(
                    acacia_audio_core::AudioVoiceId::from_raw(1),
                    std::sync::Arc::from([0.5]),
                    None,
                ),
            })
            .unwrap();
    }
    let mut active = 0;
    let mut pending = None;
    let mut output = [0.0; 2];
    let operations = measure_memory_operations(|| {
        drain_runtime_commands(&mut mixer, &mut receiver, &control, &mut active, &mut pending);
        mixer.render(&mut output, 1, 2, config.sample_rate);
    });
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert!(!receiver.is_empty());
    assert!(mixer.diagnostics().reclaim_overflow > 0);

    while !receiver.is_empty() || pending.is_some() {
        mixer.drain_reclaims();
        let operations = measure_memory_operations(|| {
            drain_runtime_commands(&mut mixer, &mut receiver, &control, &mut active, &mut pending);
            mixer.render(&mut output, 1, 2, config.sample_rate);
        });
        assert_eq!(operations.allocations, 0);
        assert_eq!(operations.deallocations, 0);
    }
}

#[test]
#[ignore = "requires a real default audio output device"]
fn audio_output_device_smoke_opens_default_stream() {
    probe_default_audio_output_device().expect("default audio output device should be usable");
}

#[test]
#[ignore = "requires a real default audio output device"]
fn audio_output_device_smoke_honors_requested_sample_rate() {
    let config = AudioMixerSettings {
        sample_rate: AUDIO_OUTPUT_PROBE_SAMPLE_RATE,
        ..AudioMixerSettings::default()
    };
    let diagnostics = AudioDiagnostics::default();
    let runtime_control = AudioRuntimeControl::new(Default::default());
    runtime_control.begin_generation();
    let (stream, resources) = AudioOutputStream::open(&config, diagnostics, runtime_control, None)
        .expect("44100 Hz default audio output stream should open");

    assert_eq!(resources.clock.sample_rate(), config.sample_rate);
    drop(stream);
}

#[test]
fn a_missing_output_device_is_refused_by_id() {
    let host = cpal::default_host();
    let Err(error) = crate::devices::find_native_device(
        &host,
        crate::AudioDeviceKind::Output,
        Some("acacia-test:no-such-device"),
    ) else {
        panic!("no such device");
    };
    assert!(
        matches!(
            &error,
            crate::devices::DeviceLookupError::InvalidDeviceId {
                kind: crate::AudioDeviceKind::Output,
                device,
                ..
            } if device == "acacia-test:no-such-device"
        ),
        "{error}"
    );
    let missing = format!("{}:no-such-device", host.id().name().to_ascii_lowercase());
    let Err(error) = crate::devices::find_native_device(&host, crate::AudioDeviceKind::Output, Some(&missing)) else {
        panic!("no such device on default host");
    };
    assert!(
        matches!(
            &error,
            crate::devices::DeviceLookupError::NotFound {
                kind: crate::AudioDeviceKind::Output,
                device,
            } if device == &missing
        ),
        "{error}"
    );
    let Err(error) = crate::devices::find_native_device(&host, crate::AudioDeviceKind::Output, Some("no-colon")) else {
        panic!("an id without a host");
    };
    assert!(
        matches!(
            &error,
            crate::devices::DeviceLookupError::InvalidDeviceId {
                kind: crate::AudioDeviceKind::Output,
                device,
                ..
            } if device == "no-colon"
        ),
        "{error}"
    );
}

#[test]
#[ignore = "requires a real default audio output device"]
fn a_reopened_output_keeps_counting_on_the_inherited_clock() {
    let config = AudioMixerSettings::default();
    let diagnostics = AudioDiagnostics::default();
    let control = AudioRuntimeControl::new(Default::default());
    control.begin_generation();
    let (owner, resources) = open_output(&config, diagnostics.clone(), control, None).expect("open the default device");
    let clock = std::sync::Arc::clone(&resources.clock);
    crate::workloads::wait::wait_until("output clock did not start", None, || {
        (clock.current_samples() > 0).then_some(())
    });
    drop(owner);
    let before = clock.current_samples();
    assert!(before > 0, "the first output counted");

    let config = AudioMixerSettings {
        sample_rate: clock.sample_rate(),
        output_device: Some(resources.format.as_ref().unwrap().device_id.clone()).filter(|id| !id.is_empty()),
        ..config
    };
    let control = AudioRuntimeControl::new(Default::default());
    control.begin_generation();
    let (owner, reopened) = open_output(&config, diagnostics, control, Some(std::sync::Arc::clone(&clock)))
        .expect("reopen the device on the inherited clock");
    assert!(std::sync::Arc::ptr_eq(&reopened.clock, &clock));
    let reopened_format = reopened.format.as_ref().unwrap();
    let previous_format = resources.format.as_ref().unwrap();
    assert_eq!(reopened_format.sample_rate, previous_format.sample_rate);
    assert_eq!(reopened_format.device_id, previous_format.device_id);
    crate::workloads::wait::wait_until("reopened output clock did not advance", None, || {
        (clock.current_samples() > before).then_some(())
    });
    let after = clock.current_samples();
    assert!(after > before, "the clock kept counting: {before} -> {after}");
    drop(owner);
}

#[test]
fn web_activation_requires_clock_progress_and_clears_on_suspension() {
    let resumed = AtomicBool::new(false);
    let mut previous = cpal::StreamInstant::ZERO;
    let at = cpal::StreamInstant::from_secs_f64;
    assert!(!observe_web_output_clock(&mut previous, at(0.0), &resumed));
    assert!(!resumed.load(Ordering::Acquire));
    assert!(observe_web_output_clock(&mut previous, at(0.1), &resumed));
    assert!(resumed.load(Ordering::Acquire));
    assert!(!observe_web_output_clock(&mut previous, at(0.2), &resumed));
    assert!(resumed.load(Ordering::Acquire));
    assert!(!observe_web_output_clock(&mut previous, at(0.2), &resumed));
    assert!(!resumed.load(Ordering::Acquire));
    assert!(observe_web_output_clock(&mut previous, at(0.3), &resumed));
    assert!(!observe_web_output_clock(&mut previous, at(0.0), &resumed));
    assert!(!resumed.load(Ordering::Acquire));
}
