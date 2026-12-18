use acacia_app::App;

use crate::RuntimeConfig;

use super::tail::add_platform_tail_plugins;

#[path = "render/packages.rs"]
mod packages;

/// Everything the standard composition adds once the device is up: the render
/// plugins, the project's packages, then the tail, which comes last as on the
/// 2D-only path so the UI finds every camera renderer the packages install.
pub(crate) fn add_platform_plugins_after_gpu(app: &mut App, config: &RuntimeConfig) {
    packages::add_platform_render_plugins_after_gpu(app, config);
    super::packages::apply_runtime_config(app, config);
    add_platform_tail_plugins(app, config);
}

/// Wire the `acacia-post` package into a 2D-only composition: the standard path
/// reaches the same wiring through [`add_platform_plugins_after_gpu`].
#[cfg(any(
    all(feature = "acacia-rendering2d", not(feature = "server")),
    all(feature = "test-fixtures", feature = "scripting")
))]
pub(crate) fn add_post_plugins(app: &mut App, config: &RuntimeConfig) {
    packages::add_post_plugins(app, config);
}

/// Drive the core render pipeline for UI and 2D compositions without a 3D
/// renderer. A 2D composition renders each active `Camera2D` as its own job.
#[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
pub(crate) fn add_core_render_pipeline(app: &mut App, config: &RuntimeConfig) {
    let _ = config;
    if app
        .world
        .get_resource::<acacia_render::AcaciaRenderPipeline>()
        .is_none()
    {
        app.add_resource(acacia_render::AcaciaRenderPipeline::new());
    }
    #[cfg(feature = "acacia-rendering2d")]
    if config.has_package("acacia-rendering2d") {
        app.schedule
            .add_exclusive_system(acacia_ecs::Phase::Render, acacia_render2d::render_2d_pipeline_system);
        return;
    }
    app.schedule
        .add_exclusive_system(acacia_ecs::Phase::Render, acacia_render::render_pipeline_system);
}
