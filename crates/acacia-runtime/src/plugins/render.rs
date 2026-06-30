use acacia_app::App;

use crate::RuntimeConfig;

use super::tail::add_platform_tail_plugins;

pub(crate) fn add_platform_plugins_after_gpu(app: &mut App, config: &RuntimeConfig) {
    add_platform_render_plugins_after_gpu(app, config);
    add_platform_tail_plugins(app, config);
}

fn add_platform_render_plugins_after_gpu(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-render3d", not(feature = "server")))]
    if config.has_package("acacia-render3d") {
        app.add_plugin(acacia_material::UnlitPlugin);
        app.add_plugin(acacia_material::LitPlugin);
        app.add_plugin(acacia_material::PbrPlugin);
    }
    #[cfg(all(feature = "acacia-terrain", not(feature = "server")))]
    if config.has_package("acacia-terrain") {
        app.add_plugin(acacia_terrain::TerrainRenderPlugin);
    }
    #[cfg(all(
        feature = "acacia-animation",
        feature = "acacia-render3d",
        not(feature = "server")
    ))]
    if config.has_package("acacia-animation") && config.has_package("acacia-render3d") {
        app.add_plugin(acacia_animation::AnimationPlugin);
    }
    // `VfxRenderPlugin` appends the vfx billboard feature after the geometry
    // passes that produce the `"depth"` slot (the GBuffer from `UnlitPlugin` /
    // `TerrainRenderPlugin`) and before the UI features, so particles
    // depth-test against the world and draw under the HUD.
    #[cfg(all(feature = "internal-particles", not(feature = "server")))]
    if config.has_particles() {
        app.add_plugin(acacia_vfx::VfxRenderPlugin);
    }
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
