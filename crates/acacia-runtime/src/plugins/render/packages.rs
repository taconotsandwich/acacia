use acacia_app::App;

use crate::RuntimeConfig;

pub(super) fn add_platform_render_plugins_after_gpu(app: &mut App, config: &RuntimeConfig) {
    let _ = (&mut *app, config);

    add_post_plugins(app, config);
    #[cfg(all(feature = "acacia-rendering3d", not(feature = "server")))]
    if config.has_package("acacia-rendering3d") {
        app.add_plugin(acacia_material::UnlitPlugin);
        app.add_plugin(acacia_material::LitPlugin);
        app.add_plugin(acacia_material::PbrPlugin);
        app.add_plugin(acacia_line::LinePlugin);
    }
    #[cfg(all(feature = "acacia-terrain3d", not(feature = "server")))]
    if config.has_package("acacia-terrain3d") {
        app.add_plugin(acacia_terrain_runtime::TerrainRenderPlugin3D);
    }
    #[cfg(all(feature = "acacia-tilemap3d", not(feature = "server")))]
    if config.has_package("acacia-tilemap3d") {
        app.add_plugin(acacia_tilemap::tilemap3d::TilemapRenderPlugin3D);
    }
    #[cfg(all(
        feature = "acacia-animation3d",
        feature = "acacia-rendering3d",
        not(feature = "server")
    ))]
    if config.has_package("acacia-animation3d") && config.has_package("acacia-rendering3d") {
        app.add_plugin(acacia_animation3d::AnimationPlugin3D);
    }
    // `VfxRenderPlugin` appends the vfx billboard feature after the geometry
    // passes that produce the `"depth"` slot (the GBuffer from `UnlitPlugin` /
    // `TerrainRenderPlugin3D`) and before the UI features, so particles
    // depth-test against the world and draw under the HUD.
    #[cfg(all(feature = "internal-particles", not(feature = "server")))]
    if config.has_particles() {
        #[cfg(feature = "acacia-particles3d")]
        if config.has_package("acacia-particles3d") {
            app.add_plugin(acacia_particles3d::ParticleRenderPlugin3D);
        }
        #[cfg(feature = "acacia-particles2d")]
        if config.has_package("acacia-particles2d") {
            app.add_plugin(acacia_particles2d::ParticleRenderPlugin2D);
        }
    }
}

/// Wire the shared post effects from their own package: the authored feature
/// constructors, the fullscreen pipelines they draw with, the zone overrides
/// of their looks, and — for a 2D-only composition — the `hdr -> ldr -> frame`
/// chain a 3D build inherits from `UnlitPlugin`. Runs before any package render
/// plugin so the 2D features pick their target knowing the chain is there.
#[cfg(all(feature = "acacia-post", not(feature = "server")))]
pub(super) fn add_post_plugins(app: &mut App, config: &RuntimeConfig) {
    if config.has_package("acacia-post") {
        acacia_post::register_authored_feature_constructors(
            acacia_render::config::RenderFeatureConstructorRegistry::ensure_in(&mut app.world),
        );
        acacia_post::install_fullscreen_pipelines(&mut app.world);
        acacia_post::ZoneOverrides::register(&mut app.world);
        #[cfg(feature = "acacia-rendering2d")]
        add_2d_post_chain(app, config);
    }
}

#[cfg(not(all(feature = "acacia-post", not(feature = "server"))))]
pub(super) fn add_post_plugins(_app: &mut App, _config: &RuntimeConfig) {}

/// `acacia-light2d` writes its lit result in the ldr format only, so a lit 2D
/// composition keeps its direct-to-frame shape until that feature can paint the
/// hdr target.
#[cfg(all(feature = "acacia-post", feature = "acacia-rendering2d", not(feature = "server")))]
fn add_2d_post_chain(app: &mut App, config: &RuntimeConfig) {
    if !config.is_2d_only() || config.has_package("acacia-lighting2d") {
        return;
    }
    let Some(pipeline) = app.world.get_resource_mut::<acacia_render::AcaciaRenderPipeline>() else {
        return;
    };
    pipeline.add_feature(Box::new(acacia_post::AcaciaTonemapFeature::new()));
    pipeline.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
}

#[cfg(all(
    test,
    feature = "acacia-post",
    not(feature = "server"),
    any(feature = "dimension-2d", feature = "dimension-3d")
))]
#[path = "../../tests/plugins/render/packages/mod.rs"]
mod tests;
