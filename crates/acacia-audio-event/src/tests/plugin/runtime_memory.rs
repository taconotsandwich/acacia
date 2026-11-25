use super::*;
use acacia_audio_bank::AudioBanksInternal as _;
use acacia_audio_core::{AudioMemory, AudioMemoryCategory};
use acacia_audio_device::AudioState;
use acacia_audio_mixer::AudioOutputMode;
use acacia_audio_mixer::config::AudioConfig;

fn config() -> AudioConfig {
    AudioConfig {
        output_mode: AudioOutputMode::Manual,
        physical_voices: 1,
        virtual_voices: 2,
        buffer_size: 64,
        max_stream_voices: 1,
        ..Default::default()
    }
}

fn close(process: &mut Option<ProcessRuntime>) {
    if let Some(runtime) = process.take() {
        let control = runtime.handles.runtime_control.clone();
        close_runtime(&control, runtime);
    }
}

#[test]
fn refused_control_storage_preserves_the_runtime_and_can_be_retried() {
    let config = config();
    let memory = AudioMemory::default();
    let mut process = None;
    let first = prepare_process_runtime(&config, Some(memory.clone()), &mut process);
    let generation = first.generation;
    let baseline = memory.usage(None).reserved_bytes;
    memory.set_limit(None, baseline).unwrap();
    let create = |handles: AudioRuntimeHandles| {
        AudioState::from_runtime(
            handles.command_tx,
            handles.clock,
            handles.diagnostics,
            handles.reclaim_rx,
            handles.runtime_control,
            handles.generation,
            true,
            &handles.effective_config,
        )
    };
    assert!(matches!(
        create(first.clone()),
        Err(acacia_audio_core::AudioError::MemoryBudget { .. })
    ));
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    assert_eq!(
        process
            .as_ref()
            .unwrap()
            .handles
            .runtime_control
            .current_generation(),
        generation
    );
    memory.set_limit(None, u64::MAX).unwrap();
    let state = create(first).unwrap();
    assert!(state.memory().usage(None).reserved_bytes > baseline);
    drop(state);
    assert_eq!(memory.usage(None).reserved_bytes, baseline);
    close(&mut process);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn runtime_and_bank_work_share_the_state_memory_limit() {
    let config = config();
    let memory = AudioMemory::default();
    let mut process = None;
    let handles = prepare_process_runtime(&config, Some(memory.clone()), &mut process);
    assert!(process.is_some());
    let state = AudioState::from_runtime(
        handles.command_tx,
        handles.clock,
        handles.diagnostics,
        handles.reclaim_rx,
        handles.runtime_control.clone(),
        handles.generation,
        true,
        &handles.effective_config,
    )
    .unwrap();
    let category = Some(AudioMemoryCategory::Streams);
    let baseline = memory.usage(category).reserved_bytes;
    state.memory().set_limit(category, baseline + 64).unwrap();
    let reservation = handles
        .runtime_control
        .memory
        .reserve(AudioMemoryCategory::Streams, 64)
        .unwrap();
    assert_eq!(state.memory().usage(category).reserved_bytes, baseline + 64);
    assert!(matches!(
        handles
            .runtime_control
            .memory
            .reserve(AudioMemoryCategory::Streams, 1),
        Err(acacia_audio_core::AudioError::MemoryBudget { available: 0, .. })
    ));
    let clip = acacia_audio_core::AudioClip::buffered(Arc::from([0.25; 32]), 48_000, 1, 32, 0.0);
    state.banks().admit([&clip]).unwrap();
    assert_eq!(
        handles.runtime_control.memory.samples().resident_bytes(),
        128
    );
    drop(state);
    drop(clip);
    assert_eq!(memory.samples().resident_bytes(), 0);
    drop(reservation);
    assert_eq!(memory.usage(category).reserved_bytes, baseline);
    close(&mut process);
}

#[test]
fn restarting_the_process_generation_keeps_its_memory_owner_and_limits() {
    let config = config();
    let memory = AudioMemory::default();
    let mut process = None;
    let first = prepare_process_runtime(&config, Some(memory.clone()), &mut process);
    memory
        .set_limit(Some(AudioMemoryCategory::Samples), 1234)
        .unwrap();
    let next = prepare_process_runtime(&config, None, &mut process);
    assert!(next.runtime_control.is_same_runtime(&first.runtime_control));
    assert!(next.runtime_control.memory.is_same(&memory));
    assert!(Arc::ptr_eq(&first.clock, &next.clock));
    assert_ne!(first.generation, next.generation);
    assert_eq!(
        next.runtime_control
            .memory
            .usage(Some(AudioMemoryCategory::Samples))
            .limit_bytes,
        1234
    );
    close(&mut process);
}

#[test]
fn refused_process_graph_reset_preserves_generation_output_and_live_commands() {
    use acacia_audio_core::VoiceId;
    use acacia_audio_mixer::state::RuntimeAudioCommand;
    use acacia_audio_mixer::{command::AudioCommand, command::VoiceStart};
    use acacia_audio_voice::voice::source::VoiceSource;
    let config = config();
    let memory = AudioMemory::default();
    let mut process = None;
    let first = prepare_process_runtime(&config, Some(memory.clone()), &mut process);
    let access = first.runtime_control.output_access().unwrap();
    first
        .command_tx
        .try_send(RuntimeAudioCommand {
            generation: first.generation,
            command: AudioCommand::PlayVoice {
                voice_id: VoiceId(1),
                source: VoiceSource::Buffer,
                clip_data: Arc::from([0.25; 1024]),
                clip_sample_rate: config.sample_rate,
                clip_channels: 1,
                start: VoiceStart::default(),
            },
        })
        .unwrap();
    let mut before = [0.0; 16];
    access.render_into(&mut before).unwrap();
    assert!(before.iter().all(|sample| *sample > 0.0));
    let retained = memory.usage(None).reserved_bytes;
    memory.set_limit(None, retained).unwrap();
    let failed = prepare_process_runtime(&config, None, &mut process);
    assert!(failed.output_error.is_some());
    assert!(failed.runtime_control.output_access().is_none());
    assert!(
        !failed
            .runtime_control
            .is_same_runtime(&first.runtime_control)
    );
    assert!(failed.runtime_control.memory.is_same(&memory));
    assert!(
        failed
            .command_tx
            .try_send(RuntimeAudioCommand {
                generation: failed.generation,
                command: AudioCommand::SetMasterVolume { volume: 0.0 },
            })
            .is_err()
    );
    assert!(owns(
        process.as_ref().unwrap(),
        &first.runtime_control,
        first.generation
    ));
    assert_eq!(first.runtime_control.current_generation(), first.generation);
    assert_eq!(first.clock.current_samples(), 8);
    assert!(Arc::ptr_eq(
        &first.runtime_control.output_access().unwrap(),
        &access
    ));
    assert_eq!(memory.usage(None).reserved_bytes, retained);
    drop(failed);
    let mut after = [0.0; 16];
    access.render_into(&mut after).unwrap();
    assert_eq!(before, after);
    first
        .command_tx
        .try_send(RuntimeAudioCommand {
            generation: first.generation,
            command: AudioCommand::SetMasterVolume { volume: 0.0 },
        })
        .unwrap();
    access.render_into(&mut after).unwrap();
    assert_eq!(after, [0.0; 16]);
    memory.set_limit(None, u64::MAX).unwrap();
    let next = prepare_process_runtime(&config, None, &mut process);
    assert!(next.output_error.is_none());
    assert!(next.runtime_control.is_same_runtime(&first.runtime_control));
    assert_ne!(next.generation, first.generation);
    access.render_into(&mut after).unwrap();
    assert_eq!(after, [0.0; 16]);
    close(&mut process);
    drop(access);
    drop(first);
    drop(next);
    assert_eq!(memory.usage(None).reserved_bytes, 0);
}

#[test]
fn promoting_another_owner_retires_the_previous_process_and_preserves_its_bank_budget() {
    let config = config();
    let mut process = None;
    let first = prepare_process_runtime(&config, None, &mut process);
    let old_access = Arc::downgrade(&first.runtime_control.output_access().unwrap());
    let (sender, _receiver) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(sender, &config);
    let bank = state.banks().create("retained").unwrap();
    let retained = state.memory();
    retained
        .set_limit(Some(AudioMemoryCategory::Samples), 1234)
        .unwrap();
    let next = prepare_process_runtime(&config, Some(retained.clone()), &mut process);
    assert!(!next.runtime_control.is_same_runtime(&first.runtime_control));
    assert_ne!(first.runtime_control.current_generation(), first.generation);
    assert!(old_access.upgrade().is_none());
    state.replace_runtime(
        next.command_tx,
        next.clock,
        next.diagnostics,
        next.reclaim_rx,
        next.runtime_control.clone(),
        next.generation,
        true,
        &next.effective_config,
    );
    assert_eq!(state.banks().info(bank).unwrap().name, "retained");
    assert!(state.memory().is_same(&retained));
    assert!(next.runtime_control.memory.is_same(&retained));
    assert_eq!(
        state
            .memory()
            .usage(Some(AudioMemoryCategory::Samples))
            .limit_bytes,
        1234
    );
    close(&mut process);
}

/// A process runtime keeps the config it first opened with, and a session on it
/// still holds soundfields to the order its own settings ask for.
#[test]
fn a_session_on_a_process_runtime_caps_soundfields_by_its_own_settings() {
    let first = AudioConfig {
        ambisonic_order: acacia_audio_mixer::schema::output::AmbisonicOrder(1),
        ..config()
    };
    let mut process = None;
    let handles = prepare_process_runtime(&first, Some(AudioMemory::default()), &mut process);
    let state = AudioState::from_runtime(
        handles.command_tx,
        handles.clock,
        handles.diagnostics,
        handles.reclaim_rx,
        handles.runtime_control,
        handles.generation,
        true,
        &handles.effective_config,
    )
    .unwrap();
    assert!(state.runtime_config_is_frozen());

    let mut app = App::new();
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_resource(AudioConfig {
        ambisonic_order: acacia_audio_mixer::schema::output::AmbisonicOrder(3),
        ..config()
    });
    app.add_resource(state);
    app.add_plugin(AudioPlugin::without_output());

    let held = app
        .world
        .resource::<AudioState>()
        .runtime_config()
        .ambisonic_order;
    assert_eq!(held, acacia_audio_mixer::schema::output::AmbisonicOrder(3));
    drop(app);
    close(&mut process);
}
