use acacia_app::App;

pub fn add_world_plugin(app: &mut App) {
    app.add_plugin(acacia_video::VideoPlugin);
}

pub fn add_cutscene_render_plugin(app: &mut App) {
    app.add_plugin(acacia_video::VideoCutsceneRenderPlugin::ldr());
}
