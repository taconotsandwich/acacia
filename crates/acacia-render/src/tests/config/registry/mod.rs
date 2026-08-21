use super::*;
use crate::graph::RenderGraph;
use crate::FeatureConfig;

struct StubFeature {
    id: &'static str,
}

impl RenderFeature for StubFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &str {
        self.id
    }
    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
}

fn stub_constructor(
    id: &'static str,
) -> impl Fn(&Table, RendererContext) -> Result<Box<dyn RenderFeature>, String> + Send + Sync + 'static
{
    move |_settings, _context| Ok(Box::new(StubFeature { id }) as Box<dyn RenderFeature>)
}

fn pipeline_config(features: Vec<FeatureConfig>) -> PipelineConfig {
    PipelineConfig {
        asset_type: None,
        rendering_path: None,
        y_sort_scale: None,
        isometric_angle: None,
        features,
    }
}

fn feature_config(id: &str) -> FeatureConfig {
    FeatureConfig {
        id: id.to_string(),
        enabled: true,
        settings: Table::new(),
    }
}

#[test]
fn construct_builds_registered_feature_and_rejects_unknown() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    assert!(!registry.contains("acacia::tonemap"));
    registry.register("acacia::tonemap", stub_constructor("acacia::tonemap"));
    assert!(registry.contains("acacia::tonemap"));

    let feature = registry
        .construct(
            "acacia::tonemap",
            &Table::new(),
            RendererContext::Renderer3D,
        )
        .expect("registered feature constructs");
    assert_eq!(feature.id(), "acacia::tonemap");

    let err = registry
        .construct(
            "acacia::missing",
            &Table::new(),
            RendererContext::Renderer3D,
        )
        .map(|_| ())
        .unwrap_err();
    assert!(
        err.contains("unknown render feature ID: \"acacia::missing\""),
        "unexpected error: {err}"
    );
}

#[test]
fn apply_merges_config_into_pipeline() {
    let mut world = World::new();
    world.insert_resource(RenderPipeline::new());
    let mut registry = RenderFeatureConstructorRegistry::new();
    registry.register("acacia::tonemap", stub_constructor("acacia::tonemap"));
    world.insert_resource(registry);

    let config = pipeline_config(vec![feature_config("acacia::tonemap")]);
    apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    let pipeline = world
        .get_resource::<RenderPipeline>()
        .expect("pipeline reinserted");
    assert_eq!(pipeline.feature_count(), 1);
    assert!(pipeline.has_feature("acacia::tonemap"));
}

#[test]
fn apply_reports_missing_registry() {
    let mut world = World::new();
    world.insert_resource(RenderPipeline::new());

    let config = pipeline_config(vec![]);
    let err = apply_authored_pipeline(&mut world, &config).unwrap_err();
    assert!(
        err.contains("RenderFeatureConstructorRegistry"),
        "unexpected error: {err}"
    );
    // The pipeline is removed before the registry is read, so it must be
    // reinserted even on this error path.
    assert!(world.get_resource::<RenderPipeline>().is_some());
}

#[test]
fn apply_reports_missing_pipeline() {
    let mut world = World::new();
    let mut registry = RenderFeatureConstructorRegistry::new();
    registry.register("acacia::tonemap", stub_constructor("acacia::tonemap"));
    world.insert_resource(registry);

    let config = pipeline_config(vec![]);
    let err = apply_authored_pipeline(&mut world, &config).unwrap_err();
    assert!(
        err.contains("no RenderPipeline resource present"),
        "unexpected error: {err}"
    );
}

#[test]
fn failed_apply_leaves_pipeline_untouched() {
    let mut world = World::new();
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(StubFeature {
        id: "acacia::composite",
    }));
    world.insert_resource(pipeline);

    // Registry is present but the referenced feature is deliberately absent.
    world.insert_resource(RenderFeatureConstructorRegistry::new());

    let config = pipeline_config(vec![feature_config("acacia::unregistered")]);
    let err = apply_authored_pipeline(&mut world, &config).unwrap_err();
    assert!(
        err.contains("unknown render feature ID"),
        "unexpected error: {err}"
    );

    let pipeline = world
        .get_resource::<RenderPipeline>()
        .expect("pipeline still present after failed apply");
    assert_eq!(pipeline.feature_count(), 1);
    assert!(pipeline.has_feature("acacia::composite"));
    assert!(!pipeline.has_feature("acacia::unregistered"));
}

#[test]
fn ensure_in_is_idempotent_and_preserves_registrations() {
    let mut world = World::new();
    RenderFeatureConstructorRegistry::ensure_in(&mut world)
        .register("acacia::tonemap", stub_constructor("acacia::tonemap"));
    // A second ensure_in must not clobber the constructor registered above.
    let registry = RenderFeatureConstructorRegistry::ensure_in(&mut world);
    assert!(registry.contains("acacia::tonemap"));
}
