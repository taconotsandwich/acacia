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
        #[cfg(feature = "acacia-animation2d")]
        if config.has_package("acacia-animation2d") {
            app.add_plugin(acacia_animation2d::SkeletonRenderPlugin2D);
        }
        #[cfg(feature = "acacia-terrain2d")]
        if config.has_package("acacia-terrain2d") {
            app.add_plugin(acacia_terrain_runtime::terrain2d::TerrainRenderPlugin2D);
        }
        #[cfg(feature = "acacia-tilemap")]
        if config.has_package("acacia-tilemap") {
            app.add_plugin(acacia_tilemap::TilemapRenderPlugin2D);
        }
        // The 3D render system draws a mixed composition and renders the
        // Camera2D jobs among its own.
        #[cfg(feature = "acacia-rendering3d")]
        if config.has_package("acacia-rendering3d") {
            app.add_plugin(acacia_render2d::InterleavedCamera2DPlugin);
        }
        #[cfg(feature = "internal-window")]
        app.add_exclusive_system(
            acacia_ecs::Phase::EarlyUpdate,
            super::window_bridge::sync_screen_size_from_window,
        );
    }
}
