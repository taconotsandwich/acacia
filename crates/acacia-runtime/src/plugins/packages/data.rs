use acacia_app::App;

use crate::RuntimeConfig;

pub(super) fn add_package_data_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(feature = "acacia-rendering2d")]
    if config.has_package("acacia-rendering2d") {
        tracing::info!("registering acacia-rendering2d package data plugins");
        app.add_plugin(acacia_render2d::SpritePlugin);
    }
    #[cfg(feature = "acacia-animation2d")]
    if config.has_package("acacia-animation2d") {
        tracing::info!("registering acacia-animation2d package data plugins");
        app.add_plugin(acacia_animation2d::AnimationPlugin2D);
    }
    #[cfg(any(feature = "acacia-tilemap", feature = "internal-server-tilemap"))]
    if config.has_package("acacia-tilemap") {
        app.add_plugin(acacia_tilemap::TilemapPlugin2D);
    }
    #[cfg(feature = "acacia-physics2d")]
    if config.has_package("acacia-physics2d") {
        app.add_plugin(acacia_physics2d_rapier::PhysicsPlugin2D);
    }
    #[cfg(any(feature = "acacia-terrain2d", feature = "internal-server-terrain2d"))]
    if config.has_package("acacia-terrain2d") {
        app.add_plugin(acacia_terrain_runtime::terrain2d::TerrainPlugin2D);
    }
}
