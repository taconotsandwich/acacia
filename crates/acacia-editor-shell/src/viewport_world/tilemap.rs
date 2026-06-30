use acacia_app::App;
use acacia_render::RenderPipeline;

pub fn add_plugins(app: &mut App) {
    app.add_plugin(acacia_tilemap::TilemapPlugin);
    app.add_plugin(acacia_tilemap::TilemapRenderPlugin);
}

pub fn remove_pipeline_features(pipeline: &mut RenderPipeline) {
    assert!(
        pipeline.remove_feature("acacia::tilemap"),
        "editor viewport pipeline must contain tilemap rendering"
    );
}

pub fn add_pipeline_features(pipeline: &mut RenderPipeline) {
    pipeline.add_feature(Box::new(acacia_tilemap::TilemapRenderFeature::with_target(
        "ldr",
    )));
}
