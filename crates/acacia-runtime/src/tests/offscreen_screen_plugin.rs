use acacia_app::App;

use super::{OffscreenScreen, OffscreenScreenPlugin, ReportedScreen};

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
