use acacia_audio_mixer::mixer::state::MixerEngineInternal;
fn fixed_capacity_config(physical_voices: u32) -> AudioMixerSettings {
    AudioMixerSettings {
        physical_voices,
        virtual_voices: physical_voices,
        ..AudioMixerSettings::default()
    }
}

fn fixed_capacity_voice(
    id: u32,
    priority: u8,
    start_at: Option<u64>,
    sample_rate: u32,
    channels: u16,
    playback_rate: f32,
) -> AudioCommand {
    let sample_count = usize::from(channels).max(1) * 16;
    AudioCommand::PlayVoice {
        voice_id: AudioVoiceId::from_raw(id),
        source: VoiceSource::Buffer,
        clip_data: vec![0.25; sample_count].into(),
        clip_sample_rate: sample_rate,
        clip_channels: channels,
        start: VoiceStart {
            priority,
            start_at: start_at.map(Into::into),
            playback_rate,
            ..VoiceStart::default()
        },
    }
}

#[test]
fn voice_table_rejects_equal_priority_and_counts_it() {
    let mut mixer = MixerEngine::new_from_config(&fixed_capacity_config(1));

    mixer
        .apply_command(fixed_capacity_voice(1, 100, None, 48_000, 1, 1.0))
        .unwrap();
    mixer
        .apply_command(fixed_capacity_voice(2, 100, None, 48_000, 1, 1.0))
        .unwrap();

    assert_eq!(mixer.active_voices.len(), 1);
    assert!(mixer.active_voices.contains_key(&AudioVoiceId::from_raw(1)));
    assert!(!mixer.active_voices.contains_key(&AudioVoiceId::from_raw(2)));
    assert_eq!(mixer.diagnostics().voices_rejected, 1);
    assert_eq!(mixer.drain_reclaims(), 1);
}

#[test]
fn voice_table_evicts_only_for_strictly_higher_priority() {
    let mut mixer = MixerEngine::new_from_config(&fixed_capacity_config(1));

    mixer
        .apply_command(fixed_capacity_voice(1, 100, None, 48_000, 1, 1.0))
        .unwrap();
    mixer
        .apply_command(fixed_capacity_voice(2, 101, None, 48_000, 1, 1.0))
        .unwrap();

    assert_eq!(mixer.active_voices.len(), 1);
    assert!(!mixer.active_voices.contains_key(&AudioVoiceId::from_raw(1)));
    assert!(mixer.active_voices.contains_key(&AudioVoiceId::from_raw(2)));
    assert_eq!(mixer.diagnostics().voices_rejected, 0);
    assert_eq!(mixer.drain_reclaims(), 1);
}

#[test]
fn scheduled_table_rejects_equal_priority_and_counts_it() {
    let mut mixer = MixerEngine::new_from_config(&fixed_capacity_config(1));

    mixer
        .apply_command(fixed_capacity_voice(1, 100, Some(1_000), 48_000, 1, 1.0))
        .unwrap();
    mixer
        .apply_command(fixed_capacity_voice(2, 100, Some(2_000), 48_000, 1, 1.0))
        .unwrap();

    assert_eq!(mixer.scheduled_voices.len(), 1);
    assert_eq!(
        mixer
            .scheduled_voices
            .iter()
            .next()
            .expect("one scheduled voice remains")
            .voice
            .id,
        AudioVoiceId::from_raw(1)
    );
    assert_eq!(mixer.diagnostics().scheduled_rejected, 1);
    assert_eq!(mixer.drain_reclaims(), 1);
}

#[test]
fn voice_tables_clamp_capacity_to_supported_range() {
    let minimum = MixerEngine::new_from_config(&fixed_capacity_config(0));
    let maximum = MixerEngine::new_from_config(&fixed_capacity_config(u32::MAX));

    assert_eq!(minimum.active_voices.capacity(), 1);
    assert_eq!(minimum.scheduled_voices.capacity(), 1);
    assert_eq!(maximum.active_voices.capacity(), 4096);
    assert_eq!(maximum.scheduled_voices.capacity(), 4096);
}

#[test]
fn play_preflight_rejects_unsupported_or_misaligned_sources() {
    let mut mixer = MixerEngine::new_from_config(&fixed_capacity_config(2));

    mixer
        .apply_command(fixed_capacity_voice(1, 128, None, 48_000, 9, 1.0))
        .unwrap();
    mixer
        .apply_command(fixed_capacity_voice(2, 128, None, 240_000, 1, 1.0))
        .unwrap();
    let mut partial_frame = fixed_capacity_voice(3, 128, None, 48_000, 2, 1.0);
    let AudioCommand::PlayVoice { clip_data, .. } = &mut partial_frame else {
        unreachable!();
    };
    *clip_data = vec![0.25; 3].into();
    mixer.apply_command(partial_frame).unwrap();

    assert!(mixer.active_voices.is_empty());
    assert_eq!(mixer.diagnostics().voices_rejected, 3);
    assert_eq!(mixer.drain_reclaims(), 3);
}

#[test]
fn voice_playback_rate_is_clamped_for_start_and_update_commands() {
    let mut mixer = MixerEngine::new_from_config(&fixed_capacity_config(1));
    let voice_id = AudioVoiceId::from_raw(7);

    mixer
        .apply_command(fixed_capacity_voice(voice_id.raw(), 128, None, 48_000, 1, 0.001))
        .unwrap();
    assert_eq!(
        mixer.active_voices.get(&voice_id).expect("voice starts").playback_rate,
        1.0 / 16.0
    );

    mixer
        .apply_command(AudioCommand::SetVoicePlaybackRate {
            voice_id,
            playback_rate: 8.0,
        })
        .unwrap();
    assert_eq!(
        mixer
            .active_voices
            .get(&voice_id)
            .expect("voice remains active")
            .playback_rate,
        4.0
    );
}

#[test]
fn update_voice_defers_replaced_spatial_storage() {
    use acacia_audio_spatial::spatial::attenuation::AudioAttenuationMode;
    use acacia_benchmark_support::counting_alloc::measure_memory_operations;

    let curve_memory = acacia_audio_core::AudioMemory::default();
    let mut mixer = MixerEngine::new_from_config(&fixed_capacity_config(1));
    let voice_id = AudioVoiceId::from_raw(8);
    let mut command = fixed_capacity_voice(voice_id.raw(), 128, None, 48_000, 1, 1.0);
    let AudioCommand::PlayVoice { start, .. } = &mut command else {
        unreachable!();
    };
    start.spatial = Some(SpatialParams {
        attenuation_model: acacia_audio_spatial::spatial::PreparedAttenuation::new(
            AudioAttenuationMode::Custom {
                curve: vec![(0.0, 1.0).into(), (10.0, 0.0).into()],
            },
            &curve_memory,
        )
        .unwrap(),
        ..SpatialParams::default()
    });
    mixer.apply_command(command).unwrap();

    let curve_bytes = curve_memory.usage(None).reserved_bytes;
    assert!(curve_bytes > 0);
    let operations = measure_memory_operations(|| {
        mixer
            .apply_command(AudioCommand::UpdateVoice {
                source_rotation: None,
                listeners: Default::default(),
                voice_id,
                volume: 0.5,
                playback_rate: 2.0,
                pan: -0.25,
                spatial: None,
            })
            .unwrap();
    });

    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    let voice = mixer.active_voices.get(&voice_id).expect("voice remains active");
    assert_eq!(voice.volume, 0.5);
    assert_eq!(voice.playback_rate, 2.0);
    assert_eq!(voice.pan, -0.25);
    assert!(voice.spatial.is_none());
    assert_eq!(curve_memory.usage(None).reserved_bytes, curve_bytes);
    assert_eq!(mixer.drain_reclaims(), 1);
    assert_eq!(curve_memory.usage(None).reserved_bytes, 0);
}

#[test]
fn update_voice_changes_a_voice_waiting_for_its_scheduled_start() {
    let mut mixer = MixerEngine::new_from_config(&fixed_capacity_config(1));
    let voice_id = AudioVoiceId::from_raw(9);
    mixer
        .apply_command(fixed_capacity_voice(voice_id.raw(), 128, Some(1_000), 48_000, 1, 1.0))
        .unwrap();

    mixer
        .apply_command(AudioCommand::UpdateVoice {
            source_rotation: None,
            listeners: Default::default(),
            voice_id,
            volume: 0.4,
            playback_rate: 2.0,
            pan: -0.5,
            spatial: Some(SpatialParams::default()),
        })
        .unwrap();

    let voice = &mixer
        .scheduled_voices
        .iter()
        .next()
        .expect("the voice remains scheduled")
        .voice;
    assert_eq!(voice.volume, 0.4);
    assert_eq!(voice.playback_rate, 2.0);
    assert_eq!(voice.pan, -0.5);
    assert!(voice.spatial.is_some());
}

#[test]
fn finished_voice_is_reclaimed_only_when_the_game_thread_drains() {
    use acacia_benchmark_support::counting_alloc::measure_memory_operations;

    let mut mixer = MixerEngine::new_from_config(&fixed_capacity_config(1));
    // The first game-thread mutex lock may initialize platform storage. Warm
    // that receiver before measuring callback work and steady-state draining.
    assert_eq!(mixer.drain_reclaims(), 0);
    mixer.prepare_render(RenderLimits::new(8, 1), 48_000).unwrap();
    mixer
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(11),
            source: VoiceSource::Buffer,
            clip_data: vec![0.25; 8].into(),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart::default(),
        })
        .unwrap();

    let mut output = [0.0; 8];
    let render_operations = measure_memory_operations(|| {
        mixer.render(&mut output, 8, 1, 48_000);
    });
    assert_eq!(render_operations.allocations, 0);
    assert_eq!(render_operations.deallocations, 0);
    assert!(mixer.active_voices.is_empty());

    let mut drained = 0;
    let drain_operations = measure_memory_operations(|| {
        drained = mixer.drain_reclaims();
    });
    assert_eq!(drained, 1);
    assert_eq!(drain_operations.allocations, 0);
    assert!(drain_operations.deallocations > 0);
}

#[test]
fn reclaim_saturation_returns_ownership_and_reserves_room_to_finish_voices() {
    use acacia_benchmark_support::counting_alloc::measure_memory_operations;

    let mut mixer = MixerEngine::new_from_config(&fixed_capacity_config(1));
    mixer
        .apply_command(fixed_capacity_voice(1, 128, None, 48_000, 1, 1.0))
        .unwrap();

    for _ in 0..10_000 {
        if mixer
            .apply_command(fixed_capacity_voice(1, 128, None, 48_000, 1, 1.0))
            .is_err()
        {
            break;
        }
    }
    assert_eq!(mixer.diagnostics().reclaim_overflow, 1);

    let overflow_command = fixed_capacity_voice(1, 128, None, 48_000, 1, 1.0);
    let mut deferred = None;
    let overflow_operations = measure_memory_operations(|| {
        deferred = Some(mixer.apply_command(overflow_command).unwrap_err());
        mixer.reset_runtime_generation();
    });
    assert_eq!(overflow_operations.allocations, 0);
    assert_eq!(overflow_operations.deallocations, 0);
    assert_eq!(mixer.diagnostics().reclaim_overflow, 2);
    assert!(mixer.active_voices.is_empty());
    mixer.drain_reclaims();
    mixer.apply_command(deferred.unwrap()).unwrap();
    assert_eq!(mixer.active_voices.len(), 1);
}

#[test]
fn disconnected_reclaimer_keeps_payloads_off_the_callback_destructor_path() {
    use acacia_audio_mixer::mixer::reclaim::reclaim_channel;
    use acacia_audio_voice::stream::diagnostics::AudioDiagnostics;
    use acacia_benchmark_support::counting_alloc::measure_memory_operations;

    let (sender, receiver) = reclaim_channel(1, &acacia_audio_core::AudioMemory::default()).unwrap();
    drop(receiver);
    let mut mixer = MixerEngine::new_realtime(
        &fixed_capacity_config(1),
        AudioDiagnostics::default(),
        sender,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let mut commands: Vec<_> = (0..100)
        .map(|_| Some(fixed_capacity_voice(1, 128, None, 48_000, 1, 1.0)))
        .collect();
    let mut blocked = false;
    let operations = measure_memory_operations(|| {
        for slot in &mut commands {
            if let Err(command) = mixer.apply_command(slot.take().unwrap()) {
                *slot = Some(command);
                blocked = true;
                break;
            }
        }
        mixer.reset_runtime_generation();
    });
    assert!(blocked);
    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert!(mixer.active_voices.is_empty());
}

#[test]
fn scheduled_voice_starts_at_its_exact_sample_inside_a_callback() {
    let mut mixer = MixerEngine::new_from_config(&fixed_capacity_config(1));
    mixer.prepare_render(RenderLimits::new(512, 1), 48_000).unwrap();
    mixer
        .apply_command(AudioCommand::PlayVoice {
            voice_id: AudioVoiceId::from_raw(21),
            source: VoiceSource::Buffer,
            clip_data: vec![1.0; 512].into(),
            clip_sample_rate: 48_000,
            clip_channels: 1,
            start: VoiceStart {
                start_at: Some((100).into()),
                ..VoiceStart::default()
            },
        })
        .unwrap();

    let mut output = [0.0; 512];
    mixer.render(&mut output, 512, 1, 48_000);

    assert!(output[..100].iter().all(|sample| *sample == 0.0));
    assert!(output[100..].iter().all(|sample| *sample == 1.0));
}

#[test]
fn buffered_resampling_is_independent_of_render_chunk_size() {
    let config = fixed_capacity_config(1);
    let clip_data: Arc<[f32]> = (0..2_048)
        .map(|sample| sample as f32 / 2_048.0)
        .collect::<Vec<_>>()
        .into();
    let command = |voice_id| AudioCommand::PlayVoice {
        voice_id: AudioVoiceId::from_raw(voice_id),
        source: VoiceSource::Buffer,
        clip_data: Arc::clone(&clip_data),
        clip_sample_rate: 44_100,
        clip_channels: 1,
        start: VoiceStart::default(),
    };
    let mut small_chunks = MixerEngine::new_from_config(&config);
    small_chunks.prepare_render(RenderLimits::new(8, 1), 48_000).unwrap();
    small_chunks.apply_command(command(1)).unwrap();
    let mut whole_callback = MixerEngine::new_from_config(&config);
    whole_callback
        .prepare_render(RenderLimits::new(512, 1), 48_000)
        .unwrap();
    whole_callback.apply_command(command(2)).unwrap();

    let mut chunked_output = [0.0; 512];
    let mut whole_output = [0.0; 512];
    small_chunks.render(&mut chunked_output, 512, 1, 48_000);
    whole_callback.render(&mut whole_output, 512, 1, 48_000);

    for (chunked, whole) in chunked_output.iter().zip(whole_output) {
        assert!((chunked - whole).abs() < 1e-5, "{chunked} != {whole}");
    }
}

#[test]
fn rejected_stream_reclaims_custom_spatial_data_off_the_callback() {
    use acacia_audio_spatial::spatial::attenuation::AudioAttenuationMode;
    use acacia_benchmark_support::counting_alloc::measure_memory_operations;

    let (_producer, consumer) = acacia_audio_voice::voice::stream::streaming_voice(48_000, 1).expect("valid stream");
    let (_release_producer, release) =
        acacia_audio_voice::voice::stream::streaming_voice(48_000, 1).expect("valid stream");
    let curve_memory = acacia_audio_core::AudioMemory::default();
    let mut mixer = MixerEngine::new_from_config(&fixed_capacity_config(2));
    // An outro stream without a loop region to leave is rejected.
    let rejected = AudioCommand::PlayStream {
        voice_id: AudioVoiceId::from_raw(32),
        stream: consumer,
        release: Some(release),
        start: VoiceStart {
            spatial: Some(SpatialParams {
                attenuation_model: acacia_audio_spatial::spatial::PreparedAttenuation::new(
                    AudioAttenuationMode::Custom {
                        curve: vec![(0.0, 1.0).into(), (1.0, 0.0).into()],
                    },
                    &curve_memory,
                )
                .unwrap(),
                ..SpatialParams::default()
            }),
            ..VoiceStart::default()
        },
    };

    let curve_bytes = curve_memory.usage(None).reserved_bytes;
    assert!(curve_bytes > 0);
    let operations = measure_memory_operations(|| mixer.apply_command(rejected).unwrap());

    assert_eq!(operations.allocations, 0);
    assert_eq!(operations.deallocations, 0);
    assert_eq!(mixer.diagnostics().voices_rejected, 1);
    assert_eq!(curve_memory.usage(None).reserved_bytes, curve_bytes);
    assert_eq!(mixer.drain_reclaims(), 1);
    assert_eq!(curve_memory.usage(None).reserved_bytes, 0);
}
