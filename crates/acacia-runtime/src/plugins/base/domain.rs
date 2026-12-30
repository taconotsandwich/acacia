use acacia_app::App;

use crate::RuntimeConfig;

pub(super) fn add_domain_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(feature = "acacia-networking")]
    if config.has_package("acacia-networking") {
        let plugin = acacia_net::NetPlugin::new();
        #[cfg(target_arch = "wasm32")]
        let plugin = plugin.same_thread();
        app.add_plugin(plugin);
        app.add_plugin(acacia_net::interest::InterestPlugin::new(
            acacia_net::interest::InterestTracker::new(Default::default()),
        ));
        #[cfg(any(feature = "scripting", feature = "scripting-rs"))]
        app.add_plugin(acacia_net::ReplicationPlugin);
    }
    #[cfg(feature = "acacia-http-server")]
    if config.has_package("acacia-http-server") {
        app.add_plugin(acacia_http_server::HttpPlugin::new());
    }
    #[cfg(all(feature = "acacia-input", not(feature = "server")))]
    if config.has_package("acacia-input") {
        if config.output == crate::PlayerOutput::Headless {
            // The input plugin opens the gamepads only when it makes this
            // resource itself.
            app.add_resource(acacia_input::engine::InputState::new().into_input());
        }
        app.add_plugin(acacia_input::InputPlugin);
        // A Rust script's text session claims the window late in the frame;
        // a C# one claims it at once as well, through the same function.
        #[cfg(feature = "acacia-window")]
        if config.has_package("acacia-window") {
            app.add_exclusive_system(acacia_ecs::Phase::LateUpdate, acacia_input_ffi::claim_game_text_input);
            #[cfg(feature = "acacia-rendering")]
            if config.has_package("acacia-rendering") {
                crate::cursor_picture::install_script_cursor_resolver(app);
            }
        }
    }
    #[cfg(all(feature = "acacia-window", feature = "acacia-rendering", not(feature = "server")))]
    if config.has_package("acacia-window") && config.has_package("acacia-rendering") {
        crate::window_icon::install_script_window_icon_resolver(app);
    }
    #[cfg(feature = "acacia-behavior")]
    if config.has_package("acacia-behavior") {
        app.add_plugin(acacia_behavior::BehaviorPlugin);
        app.add_plugin(acacia_behavior_animation::BehaviorAnimationPlugin::new(|package| {
            config.has_package(package)
        }));
    }
    #[cfg(feature = "acacia-navigation2d")]
    if config.has_package("acacia-navigation2d") {
        app.add_plugin(acacia_navigation2d::NavigationPlugin2D);
    }
    #[cfg(feature = "acacia-navigation3d")]
    if config.has_package("acacia-navigation3d") {
        app.add_plugin(acacia_navigation3d::NavigationPlugin3D);
    }
    #[cfg(feature = "acacia-physics3d")]
    if config.has_package("acacia-physics3d") {
        app.add_plugin(acacia_physics3d_rapier::PhysicsPlugin3D);
    }
    #[cfg(any(feature = "acacia-terrain3d", feature = "internal-server-terrain3d"))]
    if config.has_package("acacia-terrain3d") {
        app.add_plugin(acacia_terrain_runtime::TerrainPlugin3D);
    }
    #[cfg(any(feature = "acacia-tilemap3d", feature = "internal-server-tilemap3d"))]
    if config.has_package("acacia-tilemap3d") {
        app.add_plugin(acacia_tilemap3d::TilemapPlugin3D);
    }
    #[cfg(all(feature = "acacia-animation3d", not(feature = "acacia-rendering3d")))]
    if config.has_package("acacia-animation3d") {
        app.add_plugin(acacia_animation3d::AnimationRuntimePlugin);
    }
    #[cfg(all(feature = "acacia-animation3d", feature = "acacia-rendering3d"))]
    if config.has_package("acacia-animation3d") && !config.has_package("acacia-rendering3d") {
        app.add_plugin(acacia_animation3d::AnimationRuntimePlugin);
    }
    #[cfg(feature = "acacia-cloth")]
    if config.has_package("acacia-cloth") {
        app.add_plugin(acacia_cloth_runtime::ClothPlugin);
    }
    #[cfg(all(feature = "internal-server-cloth", not(feature = "acacia-cloth")))]
    if config.has_package("acacia-cloth") {
        app.add_plugin(acacia_cloth_runtime::ClothSimulationPlugin);
    }
    #[cfg(feature = "acacia-environment3d")]
    if config.has_package("acacia-environment3d") {
        app.add_plugin(acacia_environment::EnvironmentPlugin);
    }
    #[cfg(feature = "acacia-tweening")]
    if config.has_package("acacia-tweening") {
        app.add_plugin(acacia_tween::TweenPlugin::default());
    }
    #[cfg(feature = "acacia-water")]
    if config.has_package("acacia-water") {
        app.add_plugin(acacia_water::WaterPlugin);
    }
    #[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
    if config.has_package("acacia-rendering") {
        app.add_plugin(acacia_gizmos::GizmosPlugin);
    }
}

#[cfg(all(
    test,
    any(
        feature = "acacia-networking",
        all(
            feature = "acacia-behavior",
            feature = "acacia-animation2d",
            feature = "acacia-animation3d"
        )
    )
))]
#[path = "../../tests/plugins/base/domain/mod.rs"]
mod tests;
