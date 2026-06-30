use acacia_app::App;

use crate::RuntimeConfig;

pub(crate) fn apply_runtime_config(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(feature = "acacia-render2d")]
    if config.has_package("acacia-render2d") {
        tracing::info!("registering acacia-render2d package plugins");
        if let Some(angle) = config.isometric_angle {
            tracing::info!("installing IsometricProjection({angle} deg) from acacia.toml");
            app.add_resource(acacia_render2d::IsometricProjection::from_angle_degrees(
                angle,
            ));
        }
        if let Some(scale) = config.y_sort_scale {
            tracing::info!("installing YSortScale({scale}) from acacia.toml");
            app.add_resource(acacia_render2d::YSortScale(scale));
        }
        app.add_plugin(acacia_render2d::SpritePlugin);
        // Mirror the windowing layer's surface size into the sprite
        // `ScreenSize` resource so `prepare_sprite_view_uniform_system`
        // computes a non-degenerate ortho projection.
        #[cfg(all(feature = "internal-window", not(feature = "server")))]
        app.add_exclusive_system(acacia_ecs::Phase::EarlyUpdate, sync_screen_size_from_window);
    }
    #[cfg(feature = "acacia-physics2d")]
    if config.has_package("acacia-physics2d") {
        app.add_plugin(acacia_physics2d::Physics2DPlugin);
    }
    #[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
    if config.has_package("acacia-render2d") {
        app.add_plugin(acacia_tilemap::TilemapPlugin);
        app.add_plugin(acacia_tilemap::TilemapRenderPlugin);
    }
    #[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
    if config.has_package("acacia-render2d") {
        app.add_plugin(acacia_light2d::Light2DPlugin);
    }
    #[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
    if config.has_package("acacia-render2d") {
        app.add_plugin(acacia_render2d::SpriteRenderPlugin);
    }
}

#[cfg(all(
    feature = "acacia-render2d",
    feature = "internal-window",
    not(feature = "server")
))]
fn sync_screen_size_from_window(world: &mut acacia_ecs::World) {
    let Some(window) = world.get_resource::<acacia_window::WindowState>() else {
        return;
    };
    let width = window.width;
    let height = window.height;
    if width == 0 || height == 0 {
        return;
    }
    let needs_update = world
        .get_resource::<acacia_render2d::ScreenSize>()
        .map(|s| s.width != width || s.height != height)
        .unwrap_or(true);
    if needs_update {
        world.insert_resource(acacia_render2d::ScreenSize { width, height });
    }
}
