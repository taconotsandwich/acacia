use super::*;

/// An app with the core plugins, as every runtime starts.
fn core_app() -> App {
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    add_core_plugins(&mut app);
    app
}

fn registers(app: &App, component: &str) -> bool {
    app.world
        .resource::<acacia_node::NodeComponentRegistry>()
        .get_by_name(component)
        .is_some()
}

#[cfg(feature = "dimension-2d")]
#[test]
fn a_2d_runtime_installs_zone2d() {
    let app = core_app();

    assert!(registers(&app, "Zone2D"));
    assert!(app.world.get_resource::<acacia_zone::ZoneOverrideRegistry>().is_some());
}

#[cfg(feature = "dimension-3d")]
#[test]
fn a_3d_runtime_installs_zone3d() {
    let app = core_app();

    assert!(registers(&app, "Zone3D"));
    assert!(app.world.get_resource::<acacia_zone::ZoneOverrideRegistry>().is_some());
}

#[cfg(feature = "profiler")]
#[test]
fn runtime_with_profiler_feature_installs_profiler_plugin() {
    let app = core_app();
    assert!(app.world.get_resource::<acacia_app::ProfilerConfigRes>().is_some());
    assert!(app.world.get_resource::<acacia_app::ProfilerStateRes>().is_some());
}
