use super::*;
use acacia_app::SettingsProvider;
use acacia_loader::AssetLoaderPlugin;

#[test]
fn plugin_installs_state_and_loader() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(VideoPlugin);

    assert!(app.world.get_resource::<VideoState>().is_some());
    assert!(app.world.get_resource::<VideoLoaderRegistered>().is_some());
}

#[test]
fn shutdown_clears_live_playback_sessions() {
    let mut app = App::new();
    app.add_plugin(VideoPlugin);

    let entity = app.world.spawn();
    let id = crate::VideoSurfaceId::authored(entity, "shutdown");
    let budget = app.world.resource::<VideoState>().budget();
    let session = crate::PlaybackSession::new(
        acacia_loader::Handle::new(acacia_core::AssetId::new()),
        "project://assets/videos/shutdown.webm".to_string(),
        budget,
    );
    app.world.resource_mut::<VideoState>().sessions.insert(id, session);

    app.shutdown().expect("video shutdown succeeds");

    assert!(app.world.resource::<VideoState>().sessions.is_empty());
}

#[cfg(feature = "audio")]
#[test]
fn shutdown_retires_runtime_audio_when_the_queue_is_full() {
    let mut app = App::new();
    let config = acacia_audio::AudioMixerSettings {
        command_queue_capacity: 1,
        ..Default::default()
    };
    app.add_plugin(AssetLoaderPlugin);
    app.add_resource(config);
    app.add_plugin(acacia_audio::AudioPlugin::without_output());
    acacia_audio::engine::AudioState::of(&app.world.resource::<acacia_audio::Audio>())
        .try_send(acacia_audio::AudioCommand::SetMasterVolume { volume: 0.5 })
        .expect("fill the audio command queue");
    app.add_plugin(VideoPlugin);

    let entity = app.world.spawn();
    let id = crate::VideoSurfaceId::authored(entity, "saturated-shutdown");
    let budget = app.world.resource::<VideoState>().budget();
    let mut session = crate::PlaybackSession::new(
        acacia_loader::Handle::new(acacia_core::AssetId::new()),
        "project://assets/videos/saturated-shutdown.webm".to_string(),
        budget,
    );
    session.audio.voice = Some(17);
    app.world.resource_mut::<VideoState>().sessions.insert(id, session);

    app.shutdown()
        .expect("video shutdown succeeds despite the saturated audio queue");

    assert!(app.world.resource::<VideoState>().sessions.is_empty());
}

#[cfg(feature = "audio")]
#[test]
fn shutdown_retains_direct_audio_sessions_when_the_queue_is_full() {
    let mut app = App::new();
    let config = acacia_audio::AudioMixerSettings {
        command_queue_capacity: 1,
        ..Default::default()
    };
    let (command_tx, _command_rx) = crossbeam_channel::bounded(config.command_queue_capacity);
    let audio = acacia_audio::engine::AudioState::new(command_tx, &config);
    audio
        .try_send(acacia_audio::AudioCommand::SetMasterVolume { volume: 0.5 })
        .expect("fill the audio command queue");
    app.world.insert_resource(audio.into_audio());
    app.add_plugin(VideoPlugin);

    let entity = app.world.spawn();
    let id = crate::VideoSurfaceId::authored(entity, "direct-saturated-shutdown");
    let budget = app.world.resource::<VideoState>().budget();
    let mut session = crate::PlaybackSession::new(
        acacia_loader::Handle::new(acacia_core::AssetId::new()),
        "project://assets/videos/direct-saturated-shutdown.webm".to_string(),
        budget,
    );
    session.audio.voice = Some(17);
    app.world
        .resource_mut::<VideoState>()
        .sessions
        .insert(id.clone(), session);

    let failure = app
        .shutdown()
        .expect_err("a direct runtime cannot bypass its saturated queue");

    assert_eq!(failure.failures()[0].name(), "video-playback");
    assert_eq!(
        failure.failures()[0].message(),
        "audio command queue full while stopping video playback"
    );
    assert!(app.world.resource::<VideoState>().sessions.contains_key(&id));
}

/// The provider has to be registered for an authored
/// `settings/project/video_filesystem.toml` to load at all: the settings
/// pipeline refuses a key no provider owns, so an unregistered one would turn
/// the opt-in into a boot failure.
#[test]
fn plugin_registers_the_filesystem_setting() {
    let mut app = App::new();
    app.add_plugin(VideoPlugin);

    assert!(
        app.world
            .get_resource::<acacia_app::SettingsRegistry>()
            .expect("a settings registry")
            .get(VideoFilesystemSettings::KEY)
            .is_some()
    );
}

#[test]
#[cfg(feature = "ui")]
fn reinstall_is_idempotent() {
    let mut app = App::new();
    app.add_plugin(AssetLoaderPlugin);
    app.add_plugin(VideoPlugin);
    app.add_plugin(VideoPlugin);

    // Marker stays set after the first install.
    assert!(!app.schedule.insert_marker::<VideoSystemsRegistered>());
}

#[test]
#[cfg(feature = "ui")]
fn plugin_registers_the_video_ui_extension() {
    let mut app = App::new();
    app.add_plugin(VideoPlugin);

    let extensions = app
        .world
        .get_resource::<acacia_ui_mount::UIMountedExtensions>()
        .expect("the plugin registers the mounted extension resource");
    assert!(extensions.contains(crate::authoring::VIDEO_RUNTIME_EXTENSION));
    assert!(
        app.world
            .resource::<acacia_ui_mount::UIMountedExtensions>()
            .contains(crate::VIDEO_RUNTIME_EXTENSION)
    );
}

#[test]
#[cfg(feature = "ui")]
fn plugin_registers_the_video_ui_frame_pump() {
    let mut app = App::new();
    app.add_plugin(VideoPlugin);
    app.add_plugin(VideoPlugin);

    let pumps = app
        .world
        .get_resource::<acacia_ui_paint::UIDynamicFramePumps>()
        .expect("the plugin registers the frame-pump resource");
    // Registered once, however many times the plugin is installed: frames are
    // offered to paint exactly one time per frame.
    assert_eq!(pumps.len(), 1);
}

#[test]
fn plugin_flushes_staged_events_to_ecs_and_engine_queue() {
    let mut app = App::new();
    app.add_resource(acacia_events::EngineEventQueue::new());
    app.add_plugin(VideoPlugin);

    let entity = app.world.spawn();
    let id = crate::VideoSurfaceId::authored(entity, "flush-test");
    app.world
        .resource_mut::<VideoState>()
        .raise(&id, crate::VideoEventKind::Started);

    app.update();

    let ecs_events = app
        .world
        .read_events::<crate::VideoEvent>()
        .map(|s| s.to_vec())
        .unwrap_or_default();
    assert_eq!(ecs_events.len(), 1);
    assert_eq!(ecs_events[0].kind, crate::VideoEventKind::Started);

    let mut out = [acacia_events::FfiEngineEvent::default(); 4];
    let mut arena = Vec::new();
    let info = app.world.resource_mut::<acacia_events::EngineEventQueue>().read_batch(
        acacia_events::EventDrainQuery {
            domain_mask: acacia_events::EventBlock::VIDEO_NET_MASK,
            entity_filter: 0,
            cursor: 0,
            flags: 0,
        },
        &mut out,
        &mut arena,
    );
    assert_eq!(info.read_count, 1);
    assert_eq!(out[0].event_id, acacia_events::EventId::VIDEO_STARTED.value());
}
