use acacia_app::App;

use crate::RuntimeConfig;

pub(super) fn add_package_render_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
    if config.has_package("acacia-render2d") {
        app.add_plugin(acacia_tilemap::TilemapPlugin);
        app.add_plugin(acacia_tilemap::TilemapRenderPrepPlugin);
        #[cfg(feature = "acacia-light2d")]
        if config.has_package("acacia-light2d") {
            app.add_plugin(acacia_light2d::Light2DPlugin);
        }
        app.add_plugin(acacia_render2d::SpriteRenderPrepPlugin);
        app.add_plugin(acacia_tilemap::Render2DPlugin);
        #[cfg(feature = "internal-window")]
        app.add_exclusive_system(
            acacia_ecs::Phase::EarlyUpdate,
            super::window_bridge::sync_screen_size_from_window,
        );
    }
}
