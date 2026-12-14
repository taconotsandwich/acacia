#[cfg(not(any(
    feature = "acacia-rendering2d",
    feature = "acacia-animation2d",
    feature = "acacia-tilemap",
    feature = "internal-server-tilemap",
    feature = "acacia-physics2d",
    feature = "acacia-terrain2d",
    feature = "internal-server-terrain2d"
)))]
#[test]
fn apply_runtime_config_without_2d_packages_is_a_noop() {
    use super::*;

    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    let config = RuntimeConfig {
        engine_packages: vec![
            "acacia-core".to_string(),
            "acacia-rendering2d".to_string(),
            "acacia-physics2d".to_string(),
        ],
        ..RuntimeConfig::default()
    };

    apply_runtime_config(&mut app, &config);

    assert!(app.world.get_resource::<crate::StartupFailure>().is_none());
}
