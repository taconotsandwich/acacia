use acacia_app::App;

use crate::RuntimeConfig;

pub(super) fn add_domain_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-input", not(feature = "server")))]
    if config.has_package("acacia-input") {
        app.add_plugin(acacia_input::InputPlugin);
    }
    #[cfg(feature = "internal-physics")]
    if config.has_physics() {
        app.add_plugin(acacia_physics3d_rapier::Physics3DPlugin);
    }
    #[cfg(feature = "acacia-terrain")]
    if config.has_package("acacia-terrain") {
        app.add_plugin(acacia_terrain::TerrainPlugin);
    }
    #[cfg(all(feature = "acacia-animation", not(feature = "acacia-render3d")))]
    if config.has_package("acacia-animation") {
        app.add_plugin(acacia_animation::AnimationRuntimePlugin);
    }
    #[cfg(all(feature = "acacia-animation", feature = "acacia-render3d"))]
    if config.has_package("acacia-animation") && !config.has_package("acacia-render3d") {
        app.add_plugin(acacia_animation::AnimationRuntimePlugin);
    }
    #[cfg(feature = "acacia-cloth")]
    if config.has_package("acacia-cloth") {
        app.add_plugin(acacia_cloth::ClothPlugin);
    }
    #[cfg(feature = "acacia-camera")]
    if config.has_package("acacia-camera") {
        app.add_plugin(acacia_tween::TweenPlugin::default());
    }
}
