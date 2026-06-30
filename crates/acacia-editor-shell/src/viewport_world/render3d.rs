use acacia_app::App;
use acacia_gpu::GpuPlugin;
use acacia_material::{CompositeFeature, TonemapFeature, UnlitPlugin};
use acacia_render::{RenderGraphPlugin, RenderPipeline};

pub fn add_plugins(app: &mut App) {
    app.add_plugin(RenderGraphPlugin);
    app.add_plugin(GpuPlugin);
    app.add_plugin(UnlitPlugin);
}

pub fn remove_pipeline_features(pipeline: &mut RenderPipeline) {
    assert!(
        pipeline.remove_feature("acacia::tonemap"),
        "editor viewport pipeline must contain tonemap"
    );
    assert!(
        pipeline.remove_feature("acacia::composite"),
        "editor viewport pipeline must contain composite"
    );
}

pub fn add_tonemap_feature(pipeline: &mut RenderPipeline) {
    pipeline.add_feature(Box::new(TonemapFeature::new()));
}

pub fn add_composite_feature(pipeline: &mut RenderPipeline) {
    pipeline.add_feature(Box::new(CompositeFeature));
}
