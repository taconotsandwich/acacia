use acacia_app::App;

use crate::RuntimeConfig;

pub(super) fn add_platform_render_plugins_after_gpu(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    #[cfg(all(feature = "acacia-post", not(feature = "server")))]
    if config.has_package("acacia-post") {
        acacia_post::register_authored_feature_constructors(
            acacia_render::config::RenderFeatureConstructorRegistry::ensure_in(&mut app.world),
        );
    }
    #[cfg(all(feature = "acacia-render3d", not(feature = "server")))]
    if config.has_package("acacia-render3d") {
        app.add_plugin(acacia_material::UnlitPlugin);
        app.add_plugin(acacia_material::LitPlugin);
        app.add_plugin(acacia_material::PbrPlugin);
        app.add_plugin(acacia_line::LinePlugin);
    }
    #[cfg(all(feature = "acacia-terrain", not(feature = "server")))]
    if config.has_package("acacia-terrain") {
        app.add_plugin(acacia_terrain_runtime::TerrainRenderPlugin);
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
