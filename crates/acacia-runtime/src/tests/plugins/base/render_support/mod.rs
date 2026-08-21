use acacia_core::ComponentTypeId;

use super::*;

fn config_with(packages: &[&str]) -> RuntimeConfig {
    RuntimeConfig {
        engine_packages: packages
            .iter()
            .map(|package| (*package).to_string())
            .collect(),
        ..RuntimeConfig::default()
    }
}

#[test]
fn renderer_domain_follows_project_packages() {
    let mut app_2d = App::new();
    add_renderer_plugin(
        &mut app_2d,
        &config_with(&["acacia-rendering", "acacia-rendering2d"]),
    );
    drop(app_2d.world.resource::<acacia_render::RenderGraph>());
    assert!(app_2d
        .world
        .component_registry()
        .get(ComponentTypeId::of::<acacia_render3d::Camera3D>())
        .is_none());

    let mut app_3d = App::new();
    add_renderer_plugin(
        &mut app_3d,
        &config_with(&["acacia-rendering", "acacia-rendering3d"]),
    );
    assert!(app_3d
        .world
        .component_registry()
        .get(ComponentTypeId::of::<acacia_render3d::Camera3D>())
        .is_some());
}
