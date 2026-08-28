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
    app.world
        .resource_mut::<VideoState>()
        .sessions
        .insert(id, session);

    app.shutdown().expect("video shutdown succeeds");

    assert!(app.world.resource::<VideoState>().sessions.is_empty());
}

/// The provider has to be registered for an authored
/// `settings/project/video_filesystem.toml` to load at all: the settings
/// pipeline refuses a key no provider owns, so an unregistered one would turn
/// the opt-in into a boot failure.
#[test]
fn plugin_registers_the_filesystem_setting() {
    let mut app = App::new();
    app.add_plugin(VideoPlugin);

    assert!(app
        .world
        .get_resource::<acacia_app::SettingsRegistry>()
        .expect("a settings registry")
        .get(VideoFilesystemSettings::KEY)
        .is_some());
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
        .get_resource::<acacia_ui::UiMountedExtensions>()
        .expect("the plugin registers the mounted extension resource");
    assert!(extensions.contains(crate::authoring::VIDEO_RUNTIME_EXTENSION));
    assert!(app.world.get_resource::<UiVideoStreams>().is_some());
}

#[test]
#[cfg(feature = "ui")]
fn plugin_registers_the_video_ui_frame_pump() {
    let mut app = App::new();
    app.add_plugin(VideoPlugin);
    app.add_plugin(VideoPlugin);

    let pumps = app
        .world
        .get_resource::<acacia_ui_paint::UiDynamicFramePumps>()
        .expect("the plugin registers the frame-pump resource");
    // Registered once, however many times the plugin is installed: frames are
    // offered to paint exactly one time per frame.
    assert_eq!(pumps.len(), 1);
}
