use acacia_app::App;
use acacia_render::RenderPipeline;

pub fn add_plugins(app: &mut App) {
    app.add_plugin(acacia_render2d::SpritePlugin);
    app.add_plugin(acacia_render2d::SpriteRenderPlugin);
}

pub fn remove_pipeline_features(pipeline: &mut RenderPipeline) {
    assert!(
        pipeline.remove_feature("acacia::render2d"),
        "editor viewport pipeline must contain sprite rendering"
    );
}

pub fn add_pipeline_features(pipeline: &mut RenderPipeline) {
    pipeline.add_feature(Box::new(acacia_render2d::SpriteRenderFeature::with_target(
        "ldr",
    )));
}
