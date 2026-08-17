use acacia_app::App;

use crate::RuntimeConfig;

pub(super) fn add_package_render_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
    if config.has_package("acacia-rendering2d") {
        #[cfg(feature = "acacia-lighting2d")]
        if config.has_package("acacia-lighting2d") {
            app.add_plugin(acacia_light2d::LightPlugin2D);
        }
        app.add_plugin(acacia_render2d::RenderPlugin2D);
        #[cfg(feature = "acacia-tilemap")]
        if config.has_package("acacia-tilemap") {
            app.add_plugin(acacia_tilemap::TilemapRenderPlugin);
        }
        #[cfg(feature = "internal-window")]
        app.add_exclusive_system(
            acacia_ecs::Phase::EarlyUpdate,
            super::window_bridge::sync_screen_size_from_window,
        );
    }
}
