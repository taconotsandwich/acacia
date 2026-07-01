use acacia_app::App;

use crate::RuntimeConfig;

pub(super) fn add_render_graph_plugin(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-render", not(feature = "server")))]
    if config.has_rendering() {
        app.add_plugin(acacia_render::RenderGraphPlugin);
    }
}

pub(super) fn add_render_asset_plugins(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-render", not(feature = "server")))]
    if config.has_rendering() {
        app.add_plugin(acacia_mesh::MeshPlugin);
        app.add_plugin(acacia_image::ImagePlugin);
    }
}
