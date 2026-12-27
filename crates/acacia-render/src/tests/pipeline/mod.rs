use super::*;

mod on_demand;
mod rendering_path;
mod warmup;

struct TestFeature {
    id: &'static str,
    requires: Vec<PipelineSlot>,
    produces: Vec<PipelineSlot>,
    active: bool,
}

impl AcaciaRenderFeature for TestFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &str {
        self.id
    }
    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
    fn is_active(&self) -> bool {
        self.active
    }
}

impl crate::engine::NativeRenderFeature for TestFeature {
    fn requires(&self) -> Vec<PipelineSlot> {
        self.requires.clone()
    }
    fn produces(&self) -> Vec<PipelineSlot> {
        self.produces.clone()
    }
}

fn test_feature(
    id: &'static str,
    requires: Vec<PipelineSlot>,
    produces: Vec<PipelineSlot>,
) -> Box<dyn crate::engine::NativeRenderFeature> {
    Box::new(TestFeature {
        id,
        requires,
        produces,
        active: true,
    })
}

/// A feature named `name` that draws at `event` and `order`.
struct PlacedFeature {
    id: &'static str,
    name: &'static str,
    event: Option<RenderPassEvent>,
    order: i32,
    produces: Vec<PipelineSlot>,
}

impl AcaciaRenderFeature for PlacedFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &str {
        self.name
    }
    fn event(&self) -> Option<RenderPassEvent> {
        self.event
    }
    fn order(&self) -> i32 {
        self.order
    }
    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
}

impl crate::engine::NativeRenderFeature for PlacedFeature {
    fn produces(&self) -> Vec<PipelineSlot> {
        self.produces.clone()
    }
}

fn placed(id: &'static str, event: RenderPassEvent, order: i32) -> Box<dyn crate::engine::NativeRenderFeature> {
    Box::new(PlacedFeature {
        id,
        name: id,
        event: Some(event),
        order,
        produces: vec![],
    })
}

fn ids(pipeline: &AcaciaRenderer) -> Vec<&'static str> {
    pipeline.feature_info().iter().map(|feature| feature.id).collect()
}

#[test]
fn empty_pipeline_validates() {
    let pipeline = AcaciaRenderer::new();
    assert!(pipeline.validate().is_ok());
}

#[test]
fn valid_pipeline_validates() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(test_feature(
        "opaque",
        vec![],
        vec![PipelineSlot::Color("hdr".into()), PipelineSlot::Depth("depth".into())],
    ));
    pipeline.add_feature(test_feature(
        "tonemap",
        vec![PipelineSlot::Color("hdr".into())],
        vec![PipelineSlot::Color("ldr".into())],
    ));
    pipeline.add_feature(test_feature(
        "composite",
        vec![PipelineSlot::Color("ldr".into())],
        vec![],
    ));
    assert!(pipeline.validate().is_ok());
}

#[test]
fn unsatisfied_requirement_fails_validation() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(test_feature(
        "tonemap",
        vec![PipelineSlot::Color("hdr".into())],
        vec![PipelineSlot::Color("ldr".into())],
    ));
    let errors = pipeline.validate().unwrap_err();
    assert_eq!(errors.len(), 1);
    match &errors[0] {
        PipelineValidationError::UnsatisfiedRequirement { feature_id, missing } => {
            assert_eq!(*feature_id, "tonemap");
            assert_eq!(*missing, PipelineSlot::Color("hdr".into()));
        }
        other => panic!("unexpected validation error: {other:?}"),
    }
}

#[test]
fn external_light_buffer_is_available_to_pipeline_validation() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(test_feature(
        "lighting",
        vec![PipelineSlot::Buffer("light_buffer".into())],
        vec![PipelineSlot::Color("hdr".into())],
    ));

    assert!(pipeline.validate().is_ok());
}

#[test]
fn validation_uses_the_selected_frame_output() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(test_feature(
        "overlay",
        vec![PipelineSlot::Color("preview".into())],
        vec![],
    ));
    assert!(pipeline.validate_for_output("preview").is_ok());
    assert!(pipeline.validate().is_err());
    assert!(pipeline.validate_for_output("another_target").is_err());
}

#[test]
fn duplicate_feature_id_fails_validation() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(test_feature("opaque", vec![], vec![]));
    pipeline.add_feature(test_feature("opaque", vec![], vec![]));

    let errors = pipeline.validate().unwrap_err();

    assert!(errors.iter().any(|error| matches!(
        error,
        PipelineValidationError::DuplicateFeatureId {
            feature_id
        } if *feature_id == "opaque"
    )));
}

#[test]
fn disabled_feature_skipped_in_validation() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(test_feature(
        "tonemap",
        vec![PipelineSlot::Color("hdr".into())],
        vec![PipelineSlot::Color("ldr".into())],
    ));
    pipeline.set_feature_enabled("tonemap", false);
    assert!(pipeline.validate().is_ok());
}

#[test]
fn inactive_feature_skipped_in_validation() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(TestFeature {
        id: "tonemap",
        requires: vec![PipelineSlot::Color("hdr".into())],
        produces: vec![PipelineSlot::Color("ldr".into())],
        active: false,
    }));
    assert!(pipeline.validate().is_ok());
}

#[test]
fn remove_feature_works() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(test_feature("a", vec![], vec![]));
    pipeline.add_feature(test_feature("b", vec![], vec![]));
    assert_eq!(pipeline.feature_count(), 2);
    assert!(pipeline.remove_feature("a"));
    assert_eq!(pipeline.feature_count(), 1);
    assert!(!pipeline.remove_feature("a"));
}

#[test]
fn a_cloned_pipeline_is_edited_apart_from_its_source() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(test_feature("a", vec![], vec![]));
    pipeline.add_feature(test_feature("b", vec![], vec![]));

    let mut copy = pipeline.clone();
    assert!(copy.remove_feature("a"));
    assert!(copy.set_feature_enabled("b", false));

    let info = pipeline.feature_info();
    assert_eq!(info.iter().map(|f| f.id).collect::<Vec<_>>(), ["a", "b"]);
    assert!(info.iter().all(|f| f.enabled));
    assert_eq!(copy.feature_count(), 1);
}

#[test]
fn a_feature_lands_between_the_features_of_the_events_around_it() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(placed("composite", RenderPassEvent::Composite, 0));
    pipeline.add_feature(placed("opaque", RenderPassEvent::Opaques, 0));
    pipeline.add_feature(placed("tonemap", RenderPassEvent::PostProcessing, 500));

    pipeline.add_feature(placed("transparent", RenderPassEvent::Transparents, 300));
    pipeline.add_feature(placed("color_grading", RenderPassEvent::PostProcessing, 300));
    pipeline.add_feature(placed("first_post", RenderPassEvent::PostProcessing, -100));

    assert_eq!(
        ids(&pipeline),
        [
            "opaque",
            "transparent",
            "first_post",
            "color_grading",
            "tonemap",
            "composite"
        ]
    );
}

#[test]
fn equal_orders_break_by_id_whichever_was_added_first() {
    for added in [["b", "a"], ["a", "b"]] {
        let mut pipeline = AcaciaRenderer::new();
        pipeline.add_feature(placed("tonemap", RenderPassEvent::PostProcessing, 500));
        for id in added {
            pipeline.add_feature(placed(id, RenderPassEvent::PostProcessing, 100));
        }
        assert_eq!(ids(&pipeline), ["a", "b", "tonemap"], "added {added:?}");
    }
}

#[test]
fn features_at_the_same_place_keep_the_order_they_were_added_in() {
    let mut pipeline = AcaciaRenderer::new();
    for name in ["first", "second"] {
        pipeline.add_feature(Box::new(PlacedFeature {
            id: "a",
            name,
            event: Some(RenderPassEvent::UI),
            order: 0,
            produces: vec![],
        }));
    }

    let names: Vec<String> = pipeline
        .feature_info()
        .into_iter()
        .map(|feature| feature.name)
        .collect();
    assert_eq!(names, ["first", "second"]);
}

#[test]
fn a_feature_without_an_event_draws_where_it_was_added() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(test_feature("z", vec![], vec![]));
    pipeline.add_feature(placed("composite", RenderPassEvent::Composite, 0));
    pipeline.add_feature(test_feature("y", vec![], vec![]));
    pipeline.add_feature(placed("opaque", RenderPassEvent::Opaques, 0));
    pipeline.add_feature(placed("after_composite", RenderPassEvent::AfterComposite, 0));

    assert_eq!(ids(&pipeline), ["z", "opaque", "composite", "y", "after_composite"]);
}

#[test]
fn the_info_reports_where_each_feature_draws() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(placed("tonemap", RenderPassEvent::PostProcessing, 500));
    pipeline.add_feature(test_feature("custom", vec![], vec![]));

    let info = pipeline.feature_info();
    assert_eq!(
        info.iter()
            .map(|feature| (feature.event, feature.order))
            .collect::<Vec<_>>(),
        [(Some(RenderPassEvent::PostProcessing), 500), (None, 0)]
    );
}

#[test]
fn build_graph_calls_active_features() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    let counter = Arc::new(AtomicU32::new(0));

    struct CountingFeature(Arc<AtomicU32>);
    impl AcaciaRenderFeature for CountingFeature {
        fn id(&self) -> &'static str {
            "counter"
        }
        fn name(&self) -> &str {
            "counter"
        }
        fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
            let _ = crate::engine::with_rhi_and_world(graph, ctx, |_graph, _world| {
                self.0.fetch_add(1, Ordering::SeqCst);
            });
        }
    }

    impl crate::engine::NativeRenderFeature for CountingFeature {}

    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(CountingFeature(counter.clone())));
    pipeline.add_feature(Box::new(CountingFeature(counter.clone())));

    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();
    pipeline.build_graph(&mut graph, &world);

    assert_eq!(counter.load(Ordering::SeqCst), 2);
}

#[test]
fn build_graph_skips_disabled_features() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    let counter = Arc::new(AtomicU32::new(0));

    struct CountingFeature {
        id: &'static str,
        counter: Arc<AtomicU32>,
    }
    impl AcaciaRenderFeature for CountingFeature {
        fn id(&self) -> &'static str {
            self.id
        }
        fn name(&self) -> &str {
            self.id
        }
        fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
            let _ = crate::engine::with_rhi_and_world(graph, ctx, |_graph, _world| {
                self.counter.fetch_add(1, Ordering::SeqCst);
            });
        }
    }

    impl crate::engine::NativeRenderFeature for CountingFeature {}

    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(CountingFeature {
        id: "a",
        counter: counter.clone(),
    }));
    pipeline.add_feature(Box::new(CountingFeature {
        id: "b",
        counter: counter.clone(),
    }));
    pipeline.set_feature_enabled("b", false);

    let mut graph = RhiRenderGraph::new(1920, 1080);
    let world = World::new();
    pipeline.build_graph(&mut graph, &world);

    assert_eq!(counter.load(Ordering::SeqCst), 1);
}

#[test]
fn feature_info_reflects_state() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(test_feature("opaque", vec![], vec![PipelineSlot::Color("hdr".into())]));
    pipeline.set_feature_enabled("opaque", false);

    let info = pipeline.feature_info();
    assert_eq!(info.len(), 1);
    assert_eq!(info[0].id, "opaque");
    assert!(!info[0].enabled);
}

#[test]
fn feature_id_helpers_do_not_require_full_metadata() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(test_feature("a", vec![], vec![]));
    pipeline.add_feature(test_feature("b", vec![], vec![]));

    assert!(pipeline.has_feature("a"));
    assert_eq!(pipeline.feature_index("b"), Some(1));
    assert!(!pipeline.has_feature("missing"));
    assert_eq!(pipeline.feature_index("missing"), None);
}

#[test]
fn kind_initializers_apply_to_existing_and_later_pipelines_once_per_registration() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn initialize(_pipeline: &mut AcaciaRenderer) {
        CALLS.fetch_add(1, Ordering::SeqCst);
    }
    let mut renderers = CameraRenderers::default();
    renderers.insert_kind(CameraSourceKind::Camera2D, AcaciaRenderer::new());
    renderers.register_kind_initializer(CameraSourceKind::Camera2D, initialize);
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
    renderers.register_kind_initializer(CameraSourceKind::Camera2D, initialize);
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
    renderers.insert_kind(CameraSourceKind::Camera3D, AcaciaRenderer::new());
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
    renderers.insert_kind(CameraSourceKind::Camera2D, AcaciaRenderer::new());
    assert_eq!(CALLS.load(Ordering::SeqCst), 3);
}

#[test]
fn remove_kind_clears_kind_renderer_and_assembled_baseline() {
    let mut world = World::new();
    let mut live = AcaciaRenderer::new();
    live.add_feature(test_feature("live_pass", vec![], vec![]));
    world.insert_resource(live);

    let mut kind = AcaciaRenderer::new();
    kind.add_feature(test_feature("kind_pass", vec![], vec![]));
    let mut renderers = CameraRenderers::default();
    renderers.insert_kind(CameraSourceKind::Camera2D, kind);
    world.insert_resource(renderers);

    crate::config::assemble_default_renderers(&mut world).unwrap();
    {
        let mut renderers = world.resource_mut::<CameraRenderers>();
        let removed = renderers
            .remove_kind(CameraSourceKind::Camera2D)
            .expect("Camera2D kind renderer was present");
        assert!(removed.has_feature("kind_pass"));
        assert!(renderers.kind_renderer(CameraSourceKind::Camera2D).is_none());
        assert!(renderers.remove_kind(CameraSourceKind::Camera2D).is_none());
    }

    crate::config::assemble_default_renderers(&mut world).unwrap();
    assert!(
        world
            .resource::<CameraRenderers>()
            .kind_renderer(CameraSourceKind::Camera2D)
            .is_none(),
        "reassembly after remove_kind must not resurrect the removed kind from baseline"
    );
}
