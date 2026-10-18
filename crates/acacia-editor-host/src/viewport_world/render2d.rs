use acacia_app::App;
use acacia_render::config::RenderFeatureConstructorRegistry;

use super::pipeline::EditorViewportPipeline;

pub fn add_plugins(app: &mut App) {
    app.add_plugin(acacia_render2d::SpritePlugin);
    #[cfg(feature = "editor-package-acacia-animation2d")]
    app.add_plugin(acacia_animation2d::AnimationPlugin2D);
    app.add_plugin(acacia_render2d::SpriteRenderPrepPlugin);
    // The editor composes SpriteRenderPrepPlugin rather than RenderPlugin2D, so
    // the 2D authored-feature constructor arrives with no plugin. Register it
    // here so the Game View can apply an authored 2D renderer like built players.
    acacia_render2d::register_authored_feature_constructors(
        RenderFeatureConstructorRegistry::ensure_in(&mut app.world),
    );
}

pub fn remove_pipeline_features(_pipeline: &mut EditorViewportPipeline<'_>) {}

/// The sprites the scene camera sees draw into `hdr` among its meshes, and a
/// `Camera2D`'s layer draws over the tone-mapped image, as in a player's 3D
/// chain.
pub fn add_pipeline_features(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.insert_feature_in_canonical_order(Box::new(
        acacia_render2d::RenderFeature2D::world_sprites(),
    ));
    pipeline.add_feature(Box::new(acacia_render2d::RenderFeature2D::camera2d_layer(
        "ldr",
    )));
}
