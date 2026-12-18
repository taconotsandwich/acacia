use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use acacia_binary::Value;
use acacia_core::AssetId;

use super::*;
use crate::graph::RenderGraph;
use crate::{AcaciaRenderFeatureConfig, CameraRenderers};

/// A stand-in among the post effects, where features at the same order
/// draw by id.
struct StubFeature {
    id: &'static str,
}

impl AcaciaRenderFeature for StubFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn event(&self) -> Option<crate::RenderPassEvent> {
        Some(crate::RenderPassEvent::PostProcessing)
    }
    fn name(&self) -> &str {
        self.id
    }
    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
}

type StubResult = Result<Box<dyn AcaciaRenderFeature>, Box<dyn std::error::Error + Send + Sync>>;

fn stub_constructor(id: &'static str) -> impl Fn(&Table, CameraSourceKind) -> StubResult + Send + Sync + 'static {
    move |_settings, _context| Ok(Box::new(StubFeature { id }) as Box<dyn AcaciaRenderFeature>)
}

fn pipeline_config(features: Vec<AcaciaRenderFeatureConfig>) -> AcaciaRendererConfig {
    AcaciaRendererConfig {
        asset_type: None,
        rendering_path: None,
        isometric_angle: None,
        features,
    }
}

fn feature_config(id: &str) -> AcaciaRenderFeatureConfig {
    AcaciaRenderFeatureConfig {
        id: id.to_string(),
        enabled: true,
        settings: Table::new(),
        event: None,
        order: None,
    }
}

#[test]
fn construct_builds_registered_feature_and_rejects_unknown() {
    let mut registry = RenderFeatureConstructorRegistry::new();
    assert!(!registry.contains("acacia::tonemap"));
    registry.register("acacia::tonemap", stub_constructor("acacia::tonemap"));
    assert!(registry.contains("acacia::tonemap"));

    let feature = registry
        .construct("acacia::tonemap", &Table::new(), CameraSourceKind::Camera3D)
        .expect("registered feature constructs");
    assert_eq!(feature.id(), "acacia::tonemap");

    let err = registry
        .construct("acacia::missing", &Table::new(), CameraSourceKind::Camera3D)
        .map(|_| ())
        .unwrap_err();
    assert!(
        matches!(err, RenderConfigError::UnknownFeatureId { ref id } if id == "acacia::missing"),
        "unexpected error: {err}"
    );
}

#[test]
fn apply_merges_config_into_pipeline() {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());
    let mut registry = RenderFeatureConstructorRegistry::new();
    registry.register("acacia::tonemap", stub_constructor("acacia::tonemap"));
    world.insert_resource(registry);

    let config = pipeline_config(vec![feature_config("acacia::tonemap")]);
    apply_authored_pipeline(&mut world, &config).expect("apply succeeds");

    let pipeline = world.get_resource::<AcaciaRenderer>().expect("pipeline reinserted");
    assert_eq!(pipeline.feature_count(), 1);
    assert!(pipeline.has_feature("acacia::tonemap"));
}

#[test]
fn apply_reports_missing_registry() {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());

    let config = pipeline_config(vec![]);
    let err = apply_authored_pipeline(&mut world, &config).unwrap_err();
    assert!(
        matches!(err, RenderConfigError::MissingConstructorRegistry),
        "unexpected error: {err}"
    );
    // The pipeline is removed before the registry is read, so it must be
    // reinserted even on this error path.
    assert!(world.get_resource::<AcaciaRenderer>().is_some());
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
        matches!(err, RenderConfigError::MissingPipeline),
        "unexpected error: {err}"
    );
}

#[test]
fn failed_apply_leaves_pipeline_untouched() {
    let mut world = World::new();
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(StubFeature {
        id: "acacia::composite",
    }));
    world.insert_resource(pipeline);

    // Registry is present but the referenced feature is deliberately absent.
    world.insert_resource(RenderFeatureConstructorRegistry::new());

    let config = pipeline_config(vec![feature_config("acacia::unregistered")]);
    let err = apply_authored_pipeline(&mut world, &config).unwrap_err();
    assert!(
        matches!(
            err,
            RenderConfigError::FeatureBuildFailed { ref source }
                if matches!(
                    source.downcast_ref::<RenderConfigError>(),
                    Some(RenderConfigError::UnknownFeatureId { id }) if id == "acacia::unregistered"
                )
        ),
        "unexpected error: {err}"
    );

    let pipeline = world
        .get_resource::<AcaciaRenderer>()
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

type BuildLog = Arc<Mutex<Vec<(&'static str, usize)>>>;

/// Records, each time it builds, its id and the serial of the instance that
/// built, so a test can tell a shared instance from a rebuilt one. Draws
/// among the post effects, by id.
struct ProbeFeature {
    id: &'static str,
    serial: usize,
    log: BuildLog,
}

impl AcaciaRenderFeature for ProbeFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn event(&self) -> Option<crate::RenderPassEvent> {
        Some(crate::RenderPassEvent::PostProcessing)
    }
    fn name(&self) -> &str {
        self.id
    }
    fn build(&self, _graph: &mut RenderGraph, _world: &World) {
        self.log.lock().unwrap().push((self.id, self.serial));
    }
}

/// A registry whose constructors number each instance they build from 1, so
/// the plugin baseline's serial 0 instances stay recognisable.
fn probe_registry(log: &BuildLog) -> RenderFeatureConstructorRegistry {
    let serials = Arc::new(AtomicUsize::new(0));
    let mut registry = RenderFeatureConstructorRegistry::new();
    for id in ["acacia::bloom", "acacia::tonemap"] {
        let log = Arc::clone(log);
        let serials = Arc::clone(&serials);
        registry.register(id, move |_settings, _context| {
            Ok(Box::new(ProbeFeature {
                id,
                serial: serials.fetch_add(1, Ordering::Relaxed) + 1,
                log: Arc::clone(&log),
            }) as Box<dyn AcaciaRenderFeature>)
        });
    }
    registry
}

fn bloom_with_intensity(intensity: f64) -> AcaciaRenderFeatureConfig {
    let mut settings = Table::new();
    settings.insert("intensity".to_string(), Value::Float(intensity));
    AcaciaRenderFeatureConfig {
        settings,
        ..feature_config("acacia::bloom")
    }
}

fn built(pipeline: &AcaciaRenderer, world: &World, log: &BuildLog) -> Vec<(&'static str, usize)> {
    log.lock().unwrap().clear();
    pipeline.build_graph(&mut RenderGraph::new(1, 1), world);
    log.lock().unwrap().clone()
}

#[test]
fn each_camera_renderer_rebuilds_the_features_it_configures_and_shares_the_rest() {
    let log = BuildLog::default();
    let mut world = World::new();
    let mut baseline = AcaciaRenderer::new();
    for id in ["acacia::bloom", "acacia::tonemap"] {
        baseline.add_feature(Box::new(ProbeFeature {
            id,
            serial: 0,
            log: Arc::clone(&log),
        }));
    }
    world.insert_resource(baseline);
    world.insert_resource(probe_registry(&log));

    let soft = AssetId::from_stable_name("soft-bloom-renderer");
    let strong = AssetId::from_stable_name("strong-bloom-renderer");
    compose_camera_renderer(
        &mut world,
        soft,
        crate::CameraSourceKind::Camera3D,
        &pipeline_config(vec![bloom_with_intensity(0.5), feature_config("acacia::tonemap")]),
    )
    .expect("the soft renderer composes");
    compose_camera_renderer(
        &mut world,
        strong,
        crate::CameraSourceKind::Camera3D,
        &pipeline_config(vec![bloom_with_intensity(2.0)]),
    )
    .expect("the strong renderer composes");

    let renderers = world.resource::<CameraRenderers>();
    let soft_build = built(renderers.renderer(soft).unwrap(), &world, &log);
    let strong_build = built(renderers.renderer(strong).unwrap(), &world, &log);
    drop(renderers);
    let live_build = built(&world.resource::<AcaciaRenderer>(), &world, &log);

    // Each renderer that configures bloom gets an instance of its own, so the
    // caches a bloom instance owns are never shared between them; the tonemap
    // neither configures stays the plugin instance.
    assert_eq!(soft_build, [("acacia::bloom", 1), ("acacia::tonemap", 0)]);
    assert_eq!(strong_build, [("acacia::bloom", 2), ("acacia::tonemap", 0)]);
    // Composing a camera renderer leaves the live pipeline as it was.
    assert_eq!(live_build, [("acacia::bloom", 0), ("acacia::tonemap", 0)]);
}

#[test]
fn composing_a_camera_renderer_without_a_registry_is_an_error() {
    let mut world = World::new();
    world.insert_resource(AcaciaRenderer::new());

    let renderer = AssetId::from_stable_name("unregistered-renderer");
    let err = compose_camera_renderer(
        &mut world,
        renderer,
        crate::CameraSourceKind::Camera3D,
        &pipeline_config(vec![]),
    )
    .unwrap_err();

    assert!(
        matches!(err, RenderConfigError::MissingConstructorRegistry),
        "unexpected error: {err}"
    );
    assert!(world.get_resource::<CameraRenderers>().is_none());
}
