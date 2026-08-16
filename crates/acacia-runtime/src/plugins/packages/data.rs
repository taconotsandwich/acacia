use acacia_app::App;

use crate::RuntimeConfig;

pub(super) fn add_package_data_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(feature = "acacia-rendering2d")]
    if config.has_package("acacia-rendering2d") {
        tracing::info!("registering acacia-rendering2d package data plugins");
        install_render2d_sorting_config(app, config);
        app.add_plugin(acacia_render2d::SpritePlugin);
        app.add_plugin(acacia_animation2d::AnimationPlugin2D);
    }
    #[cfg(any(feature = "acacia-tilemap", feature = "internal-server-tilemap"))]
    if config.has_package("acacia-tilemap") {
        app.add_plugin(acacia_tilemap::TilemapPlugin);
    }
    #[cfg(feature = "acacia-physics2d")]
    if config.has_package("acacia-physics2d") {
        app.add_plugin(acacia_physics2d_rapier::PhysicsPlugin2D);
    }
}

#[cfg(feature = "acacia-rendering2d")]
fn install_render2d_sorting_config(app: &mut App, config: &RuntimeConfig) {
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
}
