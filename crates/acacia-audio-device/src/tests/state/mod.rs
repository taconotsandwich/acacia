use super::*;
use acacia_audio_clock::DspClock;
use acacia_audio_core::engine::AudioClipInternal;
use acacia_audio_mixer::mixer::reclaim::reclaim_channel;
use acacia_audio_mixer::state::options::AudioPlayOptions;
use acacia_core::engine::EntityBits;

#[test]
fn audio_state_construction() {
    let config = AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(config.command_queue_capacity);
    let state = AudioState::new(tx, &config);
    assert_eq!(state.voice_pool.virtual_count(), 0);
    assert!(state.tracked_audio_sources.is_empty());
}

#[test]
fn try_send_returns_original_command_when_queue_is_full() {
    let config = AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(1);
    let state = AudioState::new(tx, &config);
    state.try_send(AudioCommand::SetMasterVolume { volume: 0.25 }).unwrap();

    let returned = state
        .try_send(AudioCommand::SetSpeedOfSound { speed: 320.0 })
        .expect_err("the second command should be returned when the queue is full");

    let AudioCommand::SetSpeedOfSound { speed } = returned else {
        panic!("the returned command should be the rejected SetSpeedOfSound command");
    };
    assert!((speed - 320.0).abs() < f32::EPSILON);
    assert_eq!(state.diagnostics().commands_dropped, 1);
}

#[test]
fn retired_runtime_generation_rejects_commands_without_filling_the_queue() {
    let config = AudioMixerSettings::default();
    let runtime_control = AudioRuntimeControl::new(Default::default());
    let generation = runtime_control.begin_generation();
    let (command_tx, command_rx) = acacia_audio_clock::transport::runtime_channel(1);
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
        runtime_control.clone(),
        generation,
        true,
        &config,
    )
    .unwrap();
    runtime_control.retire(generation);

    let returned = state
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .expect_err("a retired runtime must reject new commands");

    assert!(matches!(returned, AudioCommand::SetMasterVolume { volume: 0.5 }));
    assert!(command_rx.is_empty());
    assert_eq!(state.diagnostics().commands_dropped, 1);
}

#[test]
fn request_stop_all_reports_whether_the_runtime_was_fenced() {
    let config = AudioMixerSettings::default();
    let (direct_tx, _direct_rx) = crossbeam_channel::bounded(1);
    assert!(!AudioState::new(direct_tx, &config).request_stop_all());

    let runtime_control = AudioRuntimeControl::new(Default::default());
    let generation = runtime_control.begin_generation();
    let (runtime_tx, _runtime_rx) = acacia_audio_clock::transport::runtime_channel(1);
    let (_reclaim_tx, reclaim_rx) = reclaim_channel(
        config.physical_voices as usize,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let state = AudioState::from_runtime(
        runtime_tx,
        Arc::new(DspClock::new(config.sample_rate)),
        AudioDiagnostics::default(),
        reclaim_rx,
        runtime_control.clone(),
        generation,
        true,
        &config,
    )
    .unwrap();

    assert!(state.request_stop_all());
    assert_ne!(runtime_control.current_generation(), generation);
}

#[test]
fn the_internal_view_reports_whether_the_runtime_froze_its_config() {
    use crate::state::internal::AudioStateInternal;
    let config = AudioMixerSettings::default();
    let (direct_tx, _direct_rx) = crossbeam_channel::bounded(1);
    let direct = AudioState::new(direct_tx, &config);
    assert!(!AudioStateInternal::runtime_config_is_frozen(&direct));
    for frozen in [false, true] {
        let control = AudioRuntimeControl::new(Default::default());
        let (sender, _receiver) = acacia_audio_clock::transport::runtime_channel(1);
        let (_reclaim_tx, reclaim_rx) = reclaim_channel(1, &control.memory).unwrap();
        let generation = control.begin_generation();
        let state = AudioState::from_runtime(
            sender,
            Arc::new(DspClock::new(config.sample_rate)),
            AudioDiagnostics::default(),
            reclaim_rx,
            control,
            generation,
            frozen,
            &config,
        )
        .unwrap();
        assert_eq!(AudioStateInternal::runtime_config_is_frozen(&state), frozen);
    }
}

#[test]
fn the_output_format_reads_back_what_the_open_output_reported() {
    use crate::state::internal::AudioStateInternal;
    let config = AudioMixerSettings::default();
    let (tx, _rx) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(tx, &config);
    assert_eq!(state.output_format(), None);
    let format = acacia_audio_io::output::AudioOutputFormat {
        buffering: Default::default(),
        backend: acacia_audio_mixer::backend::AudioBackend::Alsa,
        device_id: "hw:1".into(),
        device_name: "Speakers".into(),
        sample_rate: 44_100,
        channels: 6,
    };

    AudioStateInternal::set_output_format(&mut state, Some(format.clone()));

    assert_eq!(state.output_format(), Some(&format));
}

#[test]
fn autoplay_status_is_shared_with_the_audio_resource() {
    let config = AudioMixerSettings::default();
    let (sender, _receiver) = acacia_audio_clock::transport::runtime_channel(1);
    let control = AudioRuntimeControl::new(Default::default());
    let (_reclaim_tx, reclaim_rx) = reclaim_channel(1, &control.memory).unwrap();
    let generation = control.begin_generation();
    let state = AudioState::from_runtime(
        sender,
        Arc::new(DspClock::new(config.sample_rate)),
        AudioDiagnostics::default(),
        reclaim_rx,
        control.clone(),
        generation,
        true,
        &config,
    )
    .unwrap();
    assert!(!state.web_autoplay_resumed());
    control.autoplay_resumed.store(true, Ordering::Release);
    assert!(state.web_autoplay_resumed());
    control.autoplay_resumed.store(false, Ordering::Release);
    assert!(!state.web_autoplay_resumed());
}

#[test]
fn replacing_a_disabled_runtime_resets_unplayed_voice_state() {
    let config = AudioMixerSettings::default();
    let (old_tx, _old_rx) = crossbeam_channel::bounded(config.command_queue_capacity);
    let mut state = AudioState::new(old_tx, &config);
    let clip = acacia_audio_core::AudioClip::buffered(std::sync::Arc::from([0.25]), 48_000, 1, 1, 0.0);
    let voice_id = state.play(&clip, &AudioPlayOptions::default()).unwrap();
    crate::state::track_source(
        &mut state,
        AudioSourceKey {
            entity: Entity::new(1, 0),
            domain: AudioSourceDomain::Source3D,
        },
        vec![voice_id],
    );
    state.master_volume = 0.25;
    state.speed_of_sound = 300.0;
    state.set_listener(0, None).unwrap();
    state
        .set_listener(
            7,
            Some(acacia_audio_spatial::spatial::listeners::AudioListener::default()),
        )
        .unwrap();

    let replacement_config = AudioMixerSettings {
        physical_voices: 4,
        virtual_voices: 7,
        speed_of_sound: 330.0,
        ..AudioMixerSettings::default()
    };
    let (new_tx, _new_rx) = acacia_audio_clock::transport::runtime_channel(1);
    let (_reclaim_tx, reclaim_rx) = reclaim_channel(
        replacement_config.physical_voices as usize,
        &acacia_audio_core::AudioMemory::default(),
    )
    .unwrap();
    let runtime_control = AudioRuntimeControl::new(state.memory());
    let runtime_generation = runtime_control.begin_generation();
    state.replace_runtime(
        new_tx,
        Arc::new(DspClock::new(replacement_config.sample_rate)),
        AudioDiagnostics::default(),
        reclaim_rx,
        runtime_control,
        runtime_generation,
        true,
        &replacement_config,
    );

    assert!(state.voice_pool.virtual_voices.is_empty());
    assert_eq!(state.voice_pool.max_virtual_voices, 7);
    assert!(state.tracked_audio_sources.is_empty());
    assert_eq!(state.master_volume(), 1.0);
    assert_eq!(state.speed_of_sound(), 330.0);
    assert_eq!(
        state.listeners(),
        acacia_audio_spatial::spatial::listeners::ListenerSet::default()
    );
}

#[test]
fn play_rejects_a_buffer_with_a_partial_interleaved_frame() {
    let config = AudioMixerSettings::default();
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(tx, &config);
    let clip = acacia_audio_core::AudioClip::buffered(std::sync::Arc::from([0.0, 0.0, 0.0]), 48_000, 2, 1, 0.0);

    let error = state.play(&clip, &AudioPlayOptions::default()).unwrap_err();

    assert!(matches!(error, acacia_audio_core::AudioError::InvalidClipMetadata));
    assert!(rx.is_empty());
    assert_eq!(state.diagnostics().voices_rejected, 1);
}

#[test]
fn queue_full_play_restores_the_voice_selected_for_eviction() {
    let config = AudioMixerSettings {
        physical_voices: 1,
        virtual_voices: 1,
        command_queue_capacity: 1,
        ..AudioMixerSettings::default()
    };
    let (tx, rx) = crossbeam_channel::bounded(1);
    let mut state = AudioState::new(tx, &config);
    let clip = acacia_audio_core::AudioClip::buffered(std::sync::Arc::from([0.25]), 48_000, 1, 1, 0.0);
    let low_priority = AudioPlayOptions {
        priority: acacia_audio_core::AudioPriority::new(10),
        ..AudioPlayOptions::default()
    };
    let original = state.play(&clip, &low_priority).expect("first voice");
    rx.try_recv().expect("drain the first play command");
    state
        .try_send(AudioCommand::SetMasterVolume { volume: 0.5 })
        .expect("fill the queue");
    let high_priority = AudioPlayOptions {
        priority: acacia_audio_core::AudioPriority::new(20),
        ..AudioPlayOptions::default()
    };

    let error = state.play(&clip, &high_priority).unwrap_err();

    assert!(matches!(error, acacia_audio_core::AudioError::CommandQueueFull));
    assert_eq!(state.voice_pool.virtual_voices.len(), 1);
    assert_eq!(state.voice_pool.virtual_voices[0].id, original);
    assert_eq!(state.voice_pool.virtual_voices[0].priority, 10);
}

#[test]
fn velocity_first_observation_is_zero() {
    let v = velocity_from_delta(None, Vec3::new(5.0, 0.0, 0.0), 0.1);
    assert_eq!(v, Vec3::ZERO);
}

#[test]
fn velocity_from_continuous_motion_is_nonzero() {
    let v = velocity_from_delta(Some(Vec3::ZERO), Vec3::new(2.0, 0.0, 0.0), 0.5);
    assert_eq!(v, Vec3::new(4.0, 0.0, 0.0));
}

#[test]
fn velocity_teleport_is_zero() {
    let v = velocity_from_delta(Some(Vec3::ZERO), Vec3::new(150.0, 0.0, 0.0), 0.1);
    assert_eq!(v, Vec3::ZERO);
}

#[test]
fn velocity_tiny_dt_is_zero() {
    let v = velocity_from_delta(Some(Vec3::ZERO), Vec3::new(1.0, 0.0, 0.0), 0.0);
    assert_eq!(v, Vec3::ZERO);
}

mod banks;
mod storage;
mod transitions;
