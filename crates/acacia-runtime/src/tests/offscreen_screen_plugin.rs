use acacia_app::App;

use super::{OffscreenScreen, OffscreenScreenPlugin, ReportedScreen, headless_screen};

#[test]
fn plugin_build_registers_reported_screen_resource() {
    let mut app = App::new();
    app.add_plugin(OffscreenScreenPlugin(OffscreenScreen {
        width: 640,
        height: 480,
        scale_factor: 1.0,
        focused: true,
    }));
    let reported = app
        .world
        .get_resource::<ReportedScreen>()
        .expect("OffscreenScreenPlugin::build must register ReportedScreen");
    assert_eq!(reported.screen.width, 640);
    assert_eq!(reported.screen.height, 480);
    assert!(reported.resize_pending);
}

#[test]
fn a_headless_player_reports_the_window_its_settings_ask_for() {
    let mut app = App::new();
    let defaults = acacia_app::PlayerSettings::default();
    let screen = |width, height| OffscreenScreen {
        width,
        height,
        scale_factor: 1.0,
        focused: true,
    };
    assert_eq!(
        headless_screen(&app.world),
        screen(defaults.default_width, defaults.default_height)
    );

    app.world.insert_resource(acacia_app::PlayerSettings {
        default_width: 1280,
        default_height: 720,
        ..defaults
    });
    assert_eq!(headless_screen(&app.world), screen(1280, 720));
}
