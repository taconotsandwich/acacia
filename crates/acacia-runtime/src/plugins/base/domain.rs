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
        #[cfg(feature = "scripting")]
        app.add_plugin(acacia_net::EcsIrReplicationPlugin);
    }
    #[cfg(feature = "internal-server-http")]
    if config.has_package("acacia-http") {
        app.add_plugin(acacia_http::HttpPlugin::new());
    }
    #[cfg(all(feature = "acacia-input", not(feature = "server")))]
    if config.has_package("acacia-input") {
        app.add_plugin(acacia_input::InputPlugin);
    }
    #[cfg(feature = "acacia-behavior")]
    if config.has_package("acacia-behavior") {
        app.add_plugin(acacia_behavior::BehaviorPlugin);
    }
    #[cfg(feature = "acacia-physics3d")]
    if config.has_physics() {
        app.add_plugin(acacia_physics3d_rapier::PhysicsPlugin3D);
    }
    #[cfg(any(feature = "acacia-terrain3d", feature = "internal-server-terrain"))]
    if config.has_package("acacia-terrain3d") {
        app.add_plugin(acacia_terrain_runtime::TerrainPlugin);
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
    #[cfg(feature = "acacia-tweening")]
    if config.has_package("acacia-tweening") {
        app.add_plugin(acacia_tween::TweenPlugin::default());
    }
}

#[cfg(all(test, feature = "acacia-networking"))]
mod tests {
    #[cfg(feature = "scripting")]
    use acacia_net::EcsIrReplicationStatus;
    use acacia_net::NetworkSession;

    use super::*;

    #[test]
    fn network_package_installs_an_inert_world_session() {
        let mut app = App::new();
        let config = RuntimeConfig {
            engine_packages: vec!["acacia-networking".to_string()],
            ..RuntimeConfig::default()
        };

        add_domain_plugins(&mut app, &config);

        {
            let session = app.world.resource::<NetworkSession>();
            assert_eq!(session.status(), acacia_net::SessionStatus::default());
        }
        #[cfg(feature = "scripting")]
        assert!(app.world.get_resource::<EcsIrReplicationStatus>().is_some());
        app.shutdown().expect("network package shutdown");
    }
}
