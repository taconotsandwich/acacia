use acacia_app::App;

use super::pipeline::EditorViewportPipeline;

pub fn add_plugins(app: &mut App) {
    app.add_plugin(acacia_render2d::SpritePlugin);
    app.add_plugin(acacia_render2d::SpriteRenderPlugin);
}

pub fn remove_pipeline_features(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.remove_required_feature("acacia::render2d", "sprite rendering");
}

pub fn add_pipeline_features(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.add_feature(Box::new(acacia_render2d::SpriteRenderFeature::with_target(
        "ldr",
    )));
}
