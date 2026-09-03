use super::*;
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
