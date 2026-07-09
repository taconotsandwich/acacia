use acacia_app::App;

use super::pipeline::EditorViewportPipeline;

pub fn add_plugins(app: &mut App) {
    app.add_plugin(acacia_tilemap::TilemapPlugin);
    app.add_plugin(acacia_tilemap::TilemapRenderPrepPlugin);
}

pub fn remove_pipeline_features(_pipeline: &mut EditorViewportPipeline<'_>) {}

pub fn add_pipeline_features(_pipeline: &mut EditorViewportPipeline<'_>) {}
