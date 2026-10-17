use acacia_app::App;

use crate::RuntimeConfig;

pub(super) fn add_renderer_plugin(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
    if config.has_rendering() {
        #[cfg(feature = "acacia-rendering3d")]
        if config.has_package("acacia-rendering3d") {
            app.add_plugin(acacia_render3d::RenderPlugin3D);
            return;
        }
        app.add_plugin(acacia_render::RenderCorePlugin);
        crate::plugins::render::add_core_render_pipeline(app, config);
    }
}

pub(super) fn add_render_asset_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
    if config.has_rendering() {
        app.add_plugin(acacia_image::ImagePlugin);
        #[cfg(feature = "acacia-rendering3d")]
        if config.has_package("acacia-rendering3d") {
            app.add_plugin(acacia_mesh::MeshPlugin);
        }
    }
}

#[cfg(all(
    test,
    feature = "acacia-rendering",
    feature = "acacia-rendering3d",
    not(feature = "server")
))]
#[path = "../../tests/plugins/base/render_support/mod.rs"]
mod tests;
