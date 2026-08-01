use acacia_app::App;
use acacia_render::config::RenderFeatureConstructorRegistry;

use super::pipeline::EditorViewportPipeline;

pub fn add_plugins(app: &mut App) {
    app.add_plugin(acacia_render2d::SpritePlugin);
    app.add_plugin(acacia_animation2d::Animation2DPlugin);
    app.add_plugin(acacia_render2d::SpriteRenderPrepPlugin);
    // The editor composes SpriteRenderPrepPlugin rather than Render2DPlugin, so
    // the 2D authored-feature constructor arrives with no plugin. Register it
    // here so the Game View can apply an authored 2D renderer like built players.
    acacia_render2d::register_authored_feature_constructors(
        RenderFeatureConstructorRegistry::ensure_in(&mut app.world),
    );
}

pub fn remove_pipeline_features(_pipeline: &mut EditorViewportPipeline<'_>) {}

pub fn add_pipeline_features(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.add_feature(Box::new(acacia_render2d::Render2DFeature::with_target(
        "ldr",
    )));
}
