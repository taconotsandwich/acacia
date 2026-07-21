use acacia_app::App;

use crate::RuntimeConfig;

use super::tail::add_platform_tail_plugins;

#[path = "render/packages.rs"]
mod packages;

pub(crate) fn add_platform_plugins_after_gpu(app: &mut App, config: &RuntimeConfig) {
    packages::add_platform_render_plugins_after_gpu(app, config);
    add_platform_tail_plugins(app, config);
}

/// Install the 2D render pipeline used when a project skips the 3D material
/// plugins. Creates the `RenderPipeline` resource (if absent) and drives it
/// each frame from `Phase::Render`. Shared by the native and web 2D-only boot
/// paths; must run before the `2D` plugin group so the sprite/tilemap render
/// features have a `RenderPipeline` to register into.
#[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
pub(crate) fn add_2d_render_pipeline(app: &mut App) {
    if app
        .world
        .get_resource::<acacia_render::RenderPipeline>()
        .is_none()
    {
        app.add_resource(acacia_render::RenderPipeline::new());
    }
    app.schedule.add_exclusive_system(
        acacia_ecs::Phase::Render,
        acacia_material::render_pipeline_system,
    );
}

/// Install the fullscreen pass GPU resource needed by authored 2D renderers
/// that include composite/cutscene features, without pulling in the 3D material
/// plugin stack.
#[cfg(all(feature = "acacia-render2d", not(feature = "server")))]
pub(crate) fn add_2d_fullscreen_pipeline_resources(app: &mut App) {
    if app
        .world
        .get_resource::<acacia_material::FullscreenPipelineRes>()
        .is_some()
    {
        return;
    }

    let fullscreen_pipeline = {
        let Some(shaders) = app
            .world
            .get_resource::<acacia_shader::ShaderVariantCache>()
            .map(|cache| std::sync::Arc::clone(cache.library()))
        else {
            return;
        };
        let Some(gpu) = app.world.get_resource::<acacia_gpu::GpuDevice>() else {
            return;
        };
        match acacia_material::FullscreenPipelineRes::new(gpu, &shaders) {
            Ok(pipeline) => pipeline,
            Err(err) => {
                tracing::error!(%err, "failed to initialize 2D fullscreen pipelines");
                return;
            }
        }
    };
    app.world.insert_resource(fullscreen_pipeline);
}
