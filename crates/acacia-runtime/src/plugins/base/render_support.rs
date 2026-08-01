use acacia_app::App;

use crate::RuntimeConfig;

pub(super) fn add_renderer_plugin(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-render", not(feature = "server")))]
    if config.has_rendering() {
        #[cfg(feature = "acacia-render3d")]
        if config.has_package("acacia-render3d") {
            app.add_plugin(acacia_render3d::Render3DPlugin);
            return;
        }
        app.add_plugin(acacia_render::RenderCorePlugin);
    }
}

pub(super) fn add_render_asset_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-render", not(feature = "server")))]
    if config.has_rendering() {
        app.add_plugin(acacia_image::ImagePlugin);
        #[cfg(feature = "acacia-render3d")]
        if config.has_package("acacia-render3d") {
            app.add_plugin(acacia_mesh::MeshPlugin);
        }
    }
}

#[cfg(all(
    test,
    feature = "acacia-render",
    feature = "acacia-render3d",
    not(feature = "server")
))]
mod tests {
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
            &config_with(&["acacia-render", "acacia-render2d"]),
        );
        app_2d.world.resource::<acacia_render::RenderGraph>();
        assert!(app_2d
            .world
            .component_registry()
            .get(ComponentTypeId::of::<acacia_render3d::Camera3D>())
            .is_none());

        let mut app_3d = App::new();
        add_renderer_plugin(
            &mut app_3d,
            &config_with(&["acacia-render", "acacia-render3d"]),
        );
        assert!(app_3d
            .world
            .component_registry()
            .get(ComponentTypeId::of::<acacia_render3d::Camera3D>())
            .is_some());
    }
}
