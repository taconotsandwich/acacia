use acacia_app::App;

use crate::RuntimeConfig;

use super::tail::add_platform_tail_plugins;

#[path = "render/packages.rs"]
mod packages;

/// Everything the standard composition adds once the device is up: the render
/// plugins, the project's packages, then the tail. The UI in the tail reads
/// the live renderer's depth and composite passes as it adds its own, so the
/// 3D and post plugins come before it.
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

/// The render features the player's plugins register for `engine_packages`,
/// each with its descriptor: the features a baked renderer can name. A host
/// that bakes a project's renderers before it builds the player's app, as
/// the editor does for Play, compiles them against these.
#[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
pub fn render_feature_registry(engine_packages: &[String]) -> acacia_render::config::RenderFeatureConstructorRegistry {
    let mut registry = acacia_render::config::RenderFeatureConstructorRegistry::new();
    let has = |id: &str| engine_packages.iter().any(|package| package == id);
    let _ = (&mut registry, &has);
    #[cfg(feature = "acacia-post")]
    if has("acacia-post") {
        acacia_post::register_authored_feature_constructors(&mut registry);
    }
    #[cfg(feature = "acacia-rendering3d")]
    if has("acacia-rendering3d") {
        acacia_material::register_authored_feature_constructors(&mut registry);
    }
    #[cfg(feature = "acacia-rendering2d")]
    if has("acacia-rendering2d") {
        acacia_render2d::register_authored_feature_constructors(&mut registry);
    }
    #[cfg(feature = "acacia-ui")]
    if has("acacia-ui") {
        acacia_ui_paint::register_authored_feature_constructors(&mut registry);
    }
    registry
}

/// Drive the core render pipeline for UI and 2D compositions without a 3D
/// renderer. A 2D composition renders each active `Camera2D` as its own job.
#[cfg(all(feature = "acacia-rendering", not(feature = "server")))]
pub(crate) fn add_core_render_pipeline(app: &mut App, config: &RuntimeConfig) {
    if app.world.get_resource::<acacia_render::AcaciaRenderer>().is_none() {
        app.add_resource(acacia_render::AcaciaRenderer::new());
    }
    // The immediate overlay draws after the composite; a 3D composition's
    // material plugins add it to theirs.
    if config.has_package("acacia-rendering") && !config.has_package("acacia-rendering3d") {
        app.world
            .resource_mut::<acacia_render::AcaciaRenderer>()
            .add_feature(Box::new(acacia_render::AcaciaImmediateOverlayFeature));
    }
    #[cfg(feature = "acacia-rendering2d")]
    if config.has_package("acacia-rendering2d") {
        app.add_plugin(acacia_render2d::Camera2DJobsPlugin);
    }
    app.schedule
        .add_exclusive_system(acacia_ecs::Phase::Render, acacia_render::render_pipeline_system);
}
