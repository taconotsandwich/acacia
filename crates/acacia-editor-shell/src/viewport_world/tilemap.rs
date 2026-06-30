use acacia_app::App;

use super::pipeline::EditorViewportPipeline;

pub fn add_plugins(app: &mut App) {
    app.add_plugin(acacia_tilemap::TilemapPlugin);
    app.add_plugin(acacia_tilemap::TilemapRenderPlugin);
}

pub fn remove_pipeline_features(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.remove_required_feature("acacia::tilemap", "tilemap rendering");
}

pub fn add_pipeline_features(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.add_feature(Box::new(acacia_tilemap::TilemapRenderFeature::with_target(
        "ldr",
    )));
}
