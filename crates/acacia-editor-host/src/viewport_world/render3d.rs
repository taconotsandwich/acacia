use acacia_app::App;
use acacia_material::UnlitPlugin;
use acacia_post::{CompositeFeature, TonemapFeature};
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::ImmediateOverlayFeature;
use acacia_render3d::RenderPlugin3D;

use super::pipeline::EditorViewportPipeline;

pub fn add_plugins(app: &mut App) {
    app.add_plugin(RenderPlugin3D);
    // The viewport owner has already selected and installed its optional GPU.
    // A failed probe must remain headless rather than trigger a second,
    // panicking device initialization with unrelated default settings.
    app.add_plugin(UnlitPlugin);
    // The shared post effects are owned by the neutral acacia-post package and
    // arrive with no plugin, so register them here alongside the 3D ones and
    // build their fullscreen pipelines from the same package.
    acacia_post::register_authored_feature_constructors(
        RenderFeatureConstructorRegistry::ensure_in(&mut app.world),
    );
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    #[cfg(feature = "editor-package-acacia-rendering3d")]
    app.add_plugin(acacia_line::LinePlugin);
}

pub fn remove_pipeline_features(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.remove_required_feature("acacia::tonemap", "tonemap");
    pipeline.remove_required_feature("acacia::composite", "composite");
    pipeline.remove_required_feature("acacia::immediate_overlay", "immediate overlay");
}

pub fn add_tonemap_feature(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.add_feature(Box::new(TonemapFeature::new()));
}

pub fn add_composite_feature(pipeline: &mut EditorViewportPipeline<'_>) {
    pipeline.add_feature(Box::new(CompositeFeature));
    pipeline.add_feature(Box::new(ImmediateOverlayFeature));
}
