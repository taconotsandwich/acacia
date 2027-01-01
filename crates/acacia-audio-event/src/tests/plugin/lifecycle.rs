use super::*;
use acacia_audio_clock::AudioFade;
use acacia_audio_clock::DspClock;
use acacia_audio_clock::transport::runtime_channel;
use acacia_audio_core::AudioVoiceId;
use acacia_audio_device::state::AudioSourceVelocityCache;
use acacia_audio_device::{Audio, AudioMixer, AudioState};
use acacia_audio_mixer::components::AudioSource3D;
use acacia_audio_mixer::mixer::reclaim::reclaim_channel;
use acacia_audio_mixer::{command::AudioCommand, config::AudioMixerSettings};

#[test]
fn old_runtime_guard_cannot_retire_a_new_generation() {
    let control = AudioRuntimeControl::new(Default::default());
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
    let config = AudioMixerSettings::default();
    let control = AudioRuntimeControl::new(Default::default());
    let generation = control.begin_generation();
    let (command_tx, mut command_rx) = runtime_channel(1);
    let (_reclaim_tx, reclaim_rx) = reclaim_channel(
        config.physical_voices as usize,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let state = AudioState::from_runtime(
        command_tx,
        Arc::new(DspClock::new(config.sample_rate)),
        AudioDiagnostics::default(),
        reclaim_rx,
        control.clone(),
        generation,
        true,
        &config,
    )
    .unwrap();
    let mut app = App::new();
    app.add_resource(state.into_audio());
    register_process_audio_lifecycle(&mut app, control.clone(), generation);

    register_process_audio_lifecycle(&mut app, control.clone(), generation);

    assert_eq!(control.current_generation(), generation);
    AudioState::of(&app.world.resource::<Audio>())
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .expect("the reinstalled runtime remains live");
    assert_eq!(command_rx.pop().unwrap().generation, generation);
}

#[test]
fn audio_shutdown_retires_its_guard_without_state_and_only_once() {
    let config = AudioMixerSettings::default();
    let control = AudioRuntimeControl::new(Default::default());
    let generation = control.begin_generation();
    let (command_tx, _command_rx) = runtime_channel(1);
    let diagnostics = AudioDiagnostics::default();
    let (_reclaim_tx, reclaim_rx) = reclaim_channel(
        config.physical_voices as usize,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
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
    )
    .unwrap();
    let mut app = App::new();
    app.add_resource(state.into_audio());
    register_process_audio_lifecycle(&mut app, control.clone(), generation);
    app.world.remove_resource::<Audio>();

    app.shutdown().unwrap();

    let retired_generation = control.current_generation();
    assert_ne!(retired_generation, generation);
    drop(app);
    assert_eq!(control.current_generation(), retired_generation);
}

#[test]
fn mixer_refresh_prefers_the_installed_runtime_config() {
    let runtime_config = AudioMixerSettings {
        sample_rate: 22_050,
        physical_voices: 3,
        speed_of_sound: 111.0,
        master: acacia_audio_mixer::config::AudioMasterConfig {
            volume_db: -6.0,
            ..Default::default()
        },
        ..AudioMixerSettings::default()
    };
    let mutable_config = AudioMixerSettings {
        sample_rate: 48_000,
        physical_voices: 9,
        speed_of_sound: 222.0,
        master: acacia_audio_mixer::config::AudioMasterConfig {
            volume_db: -12.0,
            ..Default::default()
        },
        ..AudioMixerSettings::default()
    };
    let control = AudioRuntimeControl::new(Default::default());
    let generation = control.begin_generation();
    let (command_tx, _command_rx) = runtime_channel(1);
    let (_reclaim_tx, reclaim_rx) = reclaim_channel(
        runtime_config.physical_voices as usize,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let state = AudioState::from_runtime(
        command_tx,
        Arc::new(DspClock::new(runtime_config.sample_rate)),
        AudioDiagnostics::default(),
        reclaim_rx,
        control,
        generation,
        true,
        &runtime_config,
    )
    .unwrap();
    let mut app = App::new();
    app.add_resource(mutable_config);
    app.add_resource(state.into_audio());

    refresh_audio_mixer_state(&mut app.world);

    let mixer = app.world.resource::<AudioMixer>();
    assert_eq!(mixer.sample_rate(), runtime_config.sample_rate);
    assert_eq!(
        mixer.bus(acacia_audio_core::AudioBusId::MASTER).unwrap().volume,
        acacia_audio_mixer::config::db_to_linear(runtime_config.master.volume_db)
    );
}

#[test]
fn mixer_refresh_uses_mutable_config_without_a_process_runtime() {
    let initial_config = AudioMixerSettings {
        physical_voices: 3,
        ..AudioMixerSettings::default()
    };
    let mutable_config = AudioMixerSettings {
        physical_voices: 9,
        speed_of_sound: 222.0,
        master: acacia_audio_mixer::config::AudioMasterConfig {
            volume_db: -12.0,
            ..Default::default()
        },
        ..AudioMixerSettings::default()
    };
    let (command_tx, _command_rx) = crossbeam_channel::bounded(1);
    let mut app = App::new();
    app.add_resource(mutable_config.clone());
    app.add_resource(AudioState::new(command_tx, &initial_config).into_audio());

    refresh_audio_mixer_state(&mut app.world);

    let mixer = app.world.resource::<AudioMixer>();
    assert_eq!(
        mixer.bus(acacia_audio_core::AudioBusId::MASTER).unwrap().volume,
        acacia_audio_mixer::config::db_to_linear(mutable_config.master.volume_db)
    );
}

#[test]
fn stop_active_audio_voices_retains_queue_full_voices_for_retry() {
    let mut app = App::new();
    app.world.register_component::<AudioSource3D>("AudioSource3D");
    let config = AudioMixerSettings::default();
    let (command_tx, command_rx) = crossbeam_channel::bounded(1);
    app.add_resource(AudioState::new(command_tx, &config).into_audio());
    let entity = app.world.spawn();
    let voice_id = AudioVoiceId::from_raw(23);
    app.world.add_component(entity, AudioSource3D::default());
    app.world
        .get_component_mut::<AudioSource3D>(entity)
        .unwrap()
        .settings_mut()
        .instances
        .push(voice_id);
    acacia_audio_device::state::track_source(
        AudioState::of_mut(&mut app.world.resource_mut::<Audio>()),
        source3d_key(entity),
        vec![voice_id],
    );
    AudioState::of(&app.world.resource::<Audio>())
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .unwrap();

    assert_eq!(stop_active_audio_voices(&mut app.world), 0);
    assert!(
        AudioState::of(&app.world.resource::<Audio>())
            .tracked_audio_sources
            .contains_key(&source3d_key(entity))
    );
    assert_eq!(
        app.world
            .get_component::<AudioSource3D>(entity)
            .unwrap()
            .settings()
            .instances,
        vec![voice_id]
    );

    command_rx.try_recv().unwrap();
    assert_eq!(stop_active_audio_voices(&mut app.world), 1);
    assert!(
        AudioState::of(&app.world.resource::<Audio>())
            .tracked_audio_sources
            .is_empty()
    );
    assert!(
        app.world
            .get_component::<AudioSource3D>(entity)
            .unwrap()
            .settings()
            .instances
            .is_empty()
    );
}

#[test]
fn cleanup_retries_a_stop_rejected_by_the_command_queue() {
    let mut app = App::new();
    app.world.register_component::<AudioSource3D>("AudioSource3D");
    let config = AudioMixerSettings::default();
    let (command_tx, command_rx) = crossbeam_channel::bounded(1);
    app.add_resource(AudioState::new(command_tx, &config).into_audio());
    app.add_resource(AudioSourceVelocityCache::default());
    app.add_resource(AudioCleanupScratch::default());
    app.add_system(Phase::LateUpdate, audio_source_cleanup);
    let removed_source = app.world.spawn();
    let key = source3d_key(removed_source);
    let voice_id = AudioVoiceId::from_raw(29);
    acacia_audio_device::state::track_source(
        AudioState::of_mut(&mut app.world.resource_mut::<Audio>()),
        key,
        vec![voice_id],
    );
    AudioState::of(&app.world.resource::<Audio>())
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .unwrap();

    app.update();
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>())
            .tracked_audio_sources
            .get(&key),
        Some(&[voice_id][..])
    );
    assert_eq!(
        AudioState::of(&app.world.resource::<Audio>())
            .diagnostics()
            .commands_dropped,
        1
    );

    command_rx.try_recv().unwrap();
    app.update();
    assert!(
        !AudioState::of(&app.world.resource::<Audio>())
            .tracked_audio_sources
            .contains_key(&key)
    );
    let AudioCommand::StopVoice {
        voice_id: stopped_voice,
        fade,
    } = command_rx.try_recv().unwrap()
    else {
        panic!("cleanup should retry the stopped voice");
    };
    assert_eq!(stopped_voice, voice_id);
    assert_eq!(fade, AudioFade::IMMEDIATE);
}
