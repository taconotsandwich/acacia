use acacia_app::App;

use crate::RuntimeConfig;

use super::tail::add_platform_tail_plugins;

#[path = "render/packages.rs"]
mod packages;

pub(crate) fn add_platform_plugins_after_gpu(app: &mut App, config: &RuntimeConfig) {
    packages::add_platform_render_plugins_after_gpu(app, config);
    add_platform_tail_plugins(app, config);
}

/// Wire the `acacia-post` package into a 2D-only composition: the standard path
/// reaches the same wiring through [`add_platform_plugins_after_gpu`].
#[cfg(all(feature = "acacia-rendering2d", not(feature = "server")))]
pub(crate) fn add_post_plugins(app: &mut App, config: &RuntimeConfig) {
    packages::add_post_plugins(app, config);
}

/// Drive the core render pipeline for UI and 2D compositions without a 3D renderer.
#[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
pub(crate) fn add_core_render_pipeline(app: &mut App) {
    if app
        .world
        .get_resource::<acacia_render::RenderPipeline>()
        .is_none()
    {
        app.add_resource(acacia_render::RenderPipeline::new());
    }
    app.schedule.add_exclusive_system(
        acacia_ecs::Phase::Render,
        acacia_render::render_pipeline_system,
    );
}
