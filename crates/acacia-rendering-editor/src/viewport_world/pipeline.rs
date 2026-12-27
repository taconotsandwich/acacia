use acacia_app::App;
use acacia_render::AcaciaRenderer;

pub struct EditorViewportPipeline<'a> {
    pipeline: &'a mut AcaciaRenderer,
}

impl<'a> EditorViewportPipeline<'a> {
    pub fn new(pipeline: &'a mut AcaciaRenderer) -> Self {
        Self { pipeline }
    }

    pub fn remove_required_feature(&mut self, feature_id: &str, feature_name: &str) {
        assert!(
            self.pipeline.remove_feature(feature_id),
            "editor viewport pipeline must contain {feature_name}"
        );
    }

    pub fn add_feature(&mut self, feature: Box<dyn acacia_render::engine::NativeRenderFeature>) {
        self.pipeline.add_feature(feature);
    }
}

pub(super) fn route_editor_viewport_features_through_composite(app: &mut App) {
    let has_3d = app.world.get_resource::<AcaciaRenderer>().is_some();
    if !has_3d {
        app.add_plugin(acacia_render::RenderCorePlugin);
        app.add_resource(AcaciaRenderer::new());
        if app.world.get_resource::<acacia_render::CameraRenderers>().is_none() {
            app.add_resource(acacia_render::CameraRenderers::default());
        }
        app.schedule
            .add_exclusive_system(acacia_ecs::Phase::Render, acacia_render::render_pipeline_system);
        #[cfg(feature = "post")]
        install_non_3d_post_before_stages(app);
    }
    let stages =
        acacia_editor_protocol::editor_registry().entries::<acacia_editor_host::world_view::stages::WorldViewStage>();
    if has_3d {
        acacia_editor_host::world_view::stages::apply_world_view_stages(app, stages);
    } else {
        acacia_editor_host::world_view::stages::apply_world_view_stages(
            app,
            stages.iter().filter(|stage| stage.order < 70),
        );
        #[cfg(feature = "post")]
        let keep_post = reconcile_non_3d_tonemap(app);
        acacia_editor_host::world_view::stages::apply_world_view_stages(
            app,
            stages.iter().filter(|stage| stage.order >= 70),
        );
        let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
        #[cfg(feature = "post")]
        if keep_post {
            pipeline.add_feature(Box::new(acacia_post::AcaciaCompositeFeature));
        }
        pipeline.add_feature(Box::new(acacia_render::AcaciaSelectionOutlineFeature));
        pipeline.add_feature(Box::new(acacia_render::AcaciaImmediateOverlayFeature));
    }
}

#[cfg(feature = "post")]
fn install_non_3d_post_before_stages(app: &mut App) {
    acacia_post::register_authored_feature_constructors(
        &mut acacia_render::config::RenderFeatureConstructorRegistry::ensure_in(&mut app.world),
    );
    acacia_post::install_fullscreen_pipelines(&mut app.world);
    app.world
        .resource_mut::<AcaciaRenderer>()
        .add_feature(Box::new(acacia_post::AcaciaTonemapFeature::new()));
}

#[cfg(feature = "post")]
fn reconcile_non_3d_tonemap(app: &mut App) -> bool {
    let hdr = acacia_render::PipelineSlot::Color("hdr".into());
    let mut pipeline = app.world.resource_mut::<AcaciaRenderer>();
    let has_hdr_producer = pipeline
        .feature_info()
        .iter()
        .any(|feature| feature.produces.contains(&hdr));
    if !has_hdr_producer {
        pipeline.remove_feature("acacia::tonemap");
    }
    has_hdr_producer
}

#[cfg(test)]
#[path = "../tests/viewport_world/pipeline/mod.rs"]
mod tests;
