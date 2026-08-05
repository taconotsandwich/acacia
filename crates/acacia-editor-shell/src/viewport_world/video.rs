use acacia_app::App;

pub fn add_ui_plugin(app: &mut App) {
    app.add_plugin(acacia_video::VideoPlugin);
}
