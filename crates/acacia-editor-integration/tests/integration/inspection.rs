use acacia_inspection::InspectionRegistry;

#[cfg(all(feature = "acacia-behavior", feature = "acacia-graph"))]
mod behavior;

#[cfg(all(
    unix,
    feature = "acacia-animation2d",
    feature = "acacia-animation3d",
    feature = "inspection-test-support"
))]
mod animation_sessions;

#[cfg(all(
    unix,
    feature = "acacia-graph",
    feature = "acacia-animation3d",
    feature = "acacia-behavior",
    feature = "import-worker-fixtures",
    feature = "inspection-test-support"
))]
mod graph_live;

#[cfg(all(unix, feature = "acacia-ui", feature = "import-worker-fixtures"))]
mod send_play_backend;

#[cfg(all(unix, feature = "acacia-ui", feature = "import-worker-fixtures"))]
mod ui_sessions;

#[test]
fn an_app_with_every_provider_owning_plugin_serves_every_inspection_domain() {
    crate::initialize_editor_registry();
    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_plugin(acacia_node::NodePlugin);
    app.add_plugin(acacia_loader::AssetLoaderPlugin);
    app.add_plugin(acacia_script_cs::ScriptingPlugin);
    #[cfg(feature = "acacia-physics2d")]
    app.add_plugin(acacia_physics2d_rapier::PhysicsPlugin2D);
    #[cfg(feature = "acacia-physics3d")]
    app.add_plugin(acacia_physics3d_rapier::PhysicsPlugin3D);
    #[cfg(feature = "acacia-animation2d")]
    app.add_plugin(acacia_animation2d::AnimationPlugin2D);
    #[cfg(feature = "acacia-animation3d")]
    app.add_plugin(acacia_animation3d::AnimationRuntimePlugin);
    #[cfg(feature = "acacia-behavior")]
    app.add_plugin(acacia_behavior::BehaviorPlugin);
    #[cfg(feature = "acacia-ui")]
    app.add_plugin(acacia_ui::plugin::UIPlugin);
    #[cfg(feature = "acacia-audio")]
    app.add_plugin(acacia_audio::AudioPlugin::without_output());
    #[cfg(feature = "acacia-networking")]
    app.add_plugin(acacia_net::NetPlugin::new());

    let mut domains = InspectionRegistry::from_world(&app.world)
        .domains()
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut expected: Vec<&str> = [
        acacia_loader::inspection::LOADER_INSPECTION_DOMAIN,
        acacia_script_cs::ffi_inspection::FFI_INSPECTION_DOMAIN,
        #[cfg(any(feature = "acacia-physics2d", feature = "acacia-physics3d"))]
        acacia_physics_core::inspection::PHYSICS_INSPECTION_DOMAIN,
        #[cfg(feature = "acacia-animation3d")]
        acacia_animation3d::inspection::ANIMATION3D_INSPECTION_DOMAIN,
        #[cfg(feature = "acacia-animation2d")]
        acacia_animation_core::engine::SPRITE_PLAYBACK_INSPECTION_DOMAIN,
        #[cfg(feature = "acacia-animation2d")]
        acacia_animation2d::inspection::skeletal::ANIMATION2D_SKELETAL_INSPECTION_DOMAIN,
        #[cfg(feature = "acacia-behavior")]
        acacia_behavior::inspection::BEHAVIOR_INSPECTION_DOMAIN,
        #[cfg(feature = "acacia-ui")]
        acacia_ui::inspection::UI_INSPECTION_DOMAIN,
        #[cfg(feature = "acacia-audio")]
        acacia_audio::AUDIO_INSPECTION_DOMAIN,
        #[cfg(feature = "acacia-networking")]
        acacia_net::inspection::NET_INSPECTION_DOMAIN,
    ]
    .to_vec();
    domains.sort();
    expected.sort();

    assert_eq!(domains, expected);
}
