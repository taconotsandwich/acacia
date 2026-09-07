use super::*;

#[test]
fn old_runtime_guard_cannot_retire_a_new_generation() {
    let control = AudioRuntimeControl::new();
    let old_generation = control.begin_generation();
    let guard = ProcessAudioRuntimeLifecycle {
        control: control.clone(),
        generation: old_generation,
    };
    let new_generation = control.begin_generation();

    drop(guard);

    assert_eq!(control.current_generation(), new_generation);
}

#[test]
fn registering_the_same_runtime_lifecycle_keeps_the_generation_live() {
    let config = AudioConfig::default();
    let control = AudioRuntimeControl::new();
    let generation = control.begin_generation();
    let (command_tx, command_rx) = crossbeam_channel::bounded(1);
    let (_reclaim_tx, reclaim_rx) = reclaim_channel(config.physical_voices as usize);
    let state = AudioState::from_runtime(
        command_tx,
        Arc::new(DspClock::new(config.sample_rate)),
        AudioDiagnostics::default(),
        reclaim_rx,
        control.clone(),
        generation,
        true,
        &config,
    );
    let mut app = App::new();
    app.add_resource(state);
    register_process_audio_lifecycle(&mut app, control.clone(), generation);

    register_process_audio_lifecycle(&mut app, control.clone(), generation);

    assert_eq!(control.current_generation(), generation);
    app.world
        .resource::<AudioState>()
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .expect("the reinstalled runtime remains live");
    assert_eq!(command_rx.try_recv().unwrap().generation, generation);
}

#[test]
fn audio_shutdown_retires_its_guard_without_state_and_only_once() {
    let config = AudioConfig::default();
    let control = AudioRuntimeControl::new();
    let generation = control.begin_generation();
    let (command_tx, _command_rx) = crossbeam_channel::bounded(1);
    let diagnostics = AudioDiagnostics::default();
    let (_reclaim_tx, reclaim_rx) = reclaim_channel(config.physical_voices as usize);
    let clock = Arc::new(DspClock::new(config.sample_rate));
    let state = AudioState::from_runtime(
        command_tx,
        clock,
        diagnostics,
        reclaim_rx,
        control.clone(),
        generation,
        true,
        &config,
    );
    let mut app = App::new();
    app.add_resource(state);
    register_process_audio_lifecycle(&mut app, control.clone(), generation);
    app.world.remove_resource::<AudioState>();

    app.shutdown().unwrap();

    let retired_generation = control.current_generation();
    assert_ne!(retired_generation, generation);
    drop(app);
    assert_eq!(control.current_generation(), retired_generation);
}

#[test]
fn mixer_refresh_prefers_the_installed_runtime_config() {
    let runtime_config = AudioConfig {
        sample_rate: 22_050,
        physical_voices: 3,
        speed_of_sound: 111.0,
        master: crate::config::MasterConfig {
            volume_db: -6.0,
            ..Default::default()
        },
        ..AudioConfig::default()
    };
    let mutable_config = AudioConfig {
        sample_rate: 48_000,
        physical_voices: 9,
        speed_of_sound: 222.0,
        master: crate::config::MasterConfig {
            volume_db: -12.0,
            ..Default::default()
        },
        ..AudioConfig::default()
    };
    let control = AudioRuntimeControl::new();
    let generation = control.begin_generation();
    let (command_tx, _command_rx) = crossbeam_channel::bounded(1);
    let (_reclaim_tx, reclaim_rx) = reclaim_channel(runtime_config.physical_voices as usize);
    let state = AudioState::from_runtime(
        command_tx,
        Arc::new(DspClock::new(runtime_config.sample_rate)),
        AudioDiagnostics::default(),
        reclaim_rx,
        control,
        generation,
        true,
        &runtime_config,
    );
    let mut app = App::new();
    app.add_resource(mutable_config);
    app.add_resource(state);

    refresh_audio_mixer_state(&mut app.world);

    let mixer = app.world.resource::<AudioMixer>();
    assert_eq!(mixer.sample_rate(), runtime_config.sample_rate);
    assert_eq!(
        mixer.bus(crate::BusId(0)).unwrap().volume,
        crate::config::db_to_linear(runtime_config.master.volume_db)
    );
}

#[test]
fn mixer_refresh_uses_mutable_config_without_a_process_runtime() {
    let initial_config = AudioConfig {
        physical_voices: 3,
        ..AudioConfig::default()
    };
    let mutable_config = AudioConfig {
        physical_voices: 9,
        speed_of_sound: 222.0,
        master: crate::config::MasterConfig {
            volume_db: -12.0,
            ..Default::default()
        },
        ..AudioConfig::default()
    };
    let (command_tx, _command_rx) = crossbeam_channel::bounded(1);
    let mut app = App::new();
    app.add_resource(mutable_config.clone());
    app.add_resource(AudioState::new(command_tx, &initial_config));

    refresh_audio_mixer_state(&mut app.world);

    let mixer = app.world.resource::<AudioMixer>();
    assert_eq!(
        mixer.bus(crate::BusId(0)).unwrap().volume,
        crate::config::db_to_linear(mutable_config.master.volume_db)
    );
}

#[test]
fn no_output_drain_resets_generation_and_reclaims_stale_commands() {
    let config = AudioConfig::default();
    let control = AudioRuntimeControl::new();
    let old_generation = control.begin_generation();
    let (command_tx, command_rx) = crossbeam_channel::bounded(2);
    let clip_data: Arc<[f32]> = Arc::from([0.25]);
    command_tx
        .try_send(RuntimeAudioCommand {
            generation: old_generation,
            command: AudioCommand::PlayVoice {
                voice_id: VoiceId(41),
                source: crate::voice::source::VoiceSource::Buffer,
                clip_data: Arc::clone(&clip_data),
                clip_sample_rate: config.sample_rate,
                clip_channels: 1,
                start: crate::VoiceStart::default(),
            },
        })
        .unwrap();

    let new_generation = control.begin_generation();
    command_tx
        .try_send(RuntimeAudioCommand {
            generation: new_generation,
            command: AudioCommand::SetSpeedOfSound { speed: 123.0 },
        })
        .unwrap();

    let mut mixer = MixerEngine::new_from_config(&config);
    mixer.master_volume = 0.25;
    let mut app = App::new();
    app.add_resource(AudioNoOutputSink {
        engine: Mutex::new(mixer),
        command_rx,
        runtime_control: control,
        active_generation: old_generation,
    });
    app.add_system(Phase::LateUpdate, drain_no_output_audio_commands);

    app.update();

    let sink = app.world.resource::<AudioNoOutputSink>();
    let mixer = sink.engine.lock().unwrap();
    assert_eq!(mixer.master_volume, 1.0);
    assert_eq!(mixer.speed_of_sound, 123.0);
    assert!(mixer.active_voices.is_empty());
    assert_eq!(Arc::strong_count(&clip_data), 1);
}

#[test]
fn setup_drain_frees_capacity_before_a_new_runtime_generation_sends() {
    let (command_tx, command_rx) = crossbeam_channel::bounded(1);
    let stale_samples: Arc<[f32]> = Arc::from([0.25]);
    let stale_samples_weak = Arc::downgrade(&stale_samples);
    command_tx
        .try_send(RuntimeAudioCommand {
            generation: 1,
            command: AudioCommand::PlayVoice {
                voice_id: VoiceId(7),
                source: crate::VoiceSource::Buffer,
                clip_data: stale_samples,
                clip_sample_rate: 48_000,
                clip_channels: 1,
                start: crate::VoiceStart::default(),
            },
        })
        .unwrap();

    assert_eq!(drain_retired_runtime_commands(&command_rx), 1);
    assert!(stale_samples_weak.upgrade().is_none());
    command_tx
        .try_send(RuntimeAudioCommand {
            generation: 2,
            command: AudioCommand::SetMasterVolume { volume: 0.5 },
        })
        .expect("the new generation can use the reclaimed queue slot");
}

#[test]
fn stop_active_audio_voices_retains_queue_full_voices_for_retry() {
    let mut app = App::new();
    app.world
        .register_component::<AudioSource3D>("AudioSource3D");
    let config = AudioConfig::default();
    let (command_tx, command_rx) = crossbeam_channel::bounded(1);
    app.add_resource(AudioState::new(command_tx, &config));
    let entity = app.world.spawn();
    let voice_id = VoiceId(23);
    app.world.add_component(entity, AudioSource3D::default());
    app.world
        .get_component_mut::<AudioSource3D>(entity)
        .unwrap()
        .instances
        .push(voice_id);
    app.world
        .resource_mut::<AudioState>()
        .tracked_audio_sources
        .insert(source3d_key(entity), vec![voice_id]);
    app.world
        .resource::<AudioState>()
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .unwrap();

    assert_eq!(stop_active_audio_voices(&mut app.world), 0);
    assert!(app
        .world
        .resource::<AudioState>()
        .tracked_audio_sources
        .contains_key(&source3d_key(entity)));
    assert_eq!(
        app.world
            .get_component::<AudioSource3D>(entity)
            .unwrap()
            .instances,
        vec![voice_id]
    );

    command_rx.try_recv().unwrap();
    assert_eq!(stop_active_audio_voices(&mut app.world), 1);
    assert!(app
        .world
        .resource::<AudioState>()
        .tracked_audio_sources
        .is_empty());
    assert!(app
        .world
        .get_component::<AudioSource3D>(entity)
        .unwrap()
        .instances
        .is_empty());
}

#[test]
fn cleanup_retries_a_stop_rejected_by_the_command_queue() {
    let mut app = App::new();
    app.world
        .register_component::<AudioSource3D>("AudioSource3D");
    let config = AudioConfig::default();
    let (command_tx, command_rx) = crossbeam_channel::bounded(1);
    app.add_resource(AudioState::new(command_tx, &config));
    app.add_resource(AudioSourceVelocityCache::default());
    app.add_resource(AudioCleanupScratch::default());
    app.add_system(Phase::LateUpdate, audio_source_cleanup);
    let removed_source = app.world.spawn();
    let key = source3d_key(removed_source);
    let voice_id = VoiceId(29);
    app.world
        .resource_mut::<AudioState>()
        .tracked_audio_sources
        .insert(key, vec![voice_id]);
    app.world
        .resource::<AudioState>()
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .unwrap();

    app.update();
    assert_eq!(
        app.world
            .resource::<AudioState>()
            .tracked_audio_sources
            .get(&key),
        Some(&vec![voice_id])
    );
    assert_eq!(
        app.world
            .resource::<AudioState>()
            .diagnostics()
            .commands_dropped,
        1
    );

    command_rx.try_recv().unwrap();
    app.update();
    assert!(!app
        .world
        .resource::<AudioState>()
        .tracked_audio_sources
        .contains_key(&key));
    let AudioCommand::StopVoice {
        voice_id: stopped_voice,
        fade,
    } = command_rx.try_recv().unwrap()
    else {
        panic!("cleanup should retry the stopped voice");
    };
    assert_eq!(stopped_voice, voice_id);
    assert_eq!(fade, Fade::NONE);
}
