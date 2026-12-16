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
    fn requires(&self) -> Vec<PipelineSlot> {
        self.requires.clone()
    }
    fn produces(&self) -> Vec<PipelineSlot> {
        self.produces.clone()
    }
    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
    fn is_active(&self) -> bool {
        self.active
    }
}

fn test_feature(
    id: &'static str,
    requires: Vec<PipelineSlot>,
    produces: Vec<PipelineSlot>,
) -> Box<dyn AcaciaRenderFeature> {
    Box::new(TestFeature {
        id,
        requires,
        produces,
        active: true,
    })
}

#[test]
fn empty_pipeline_validates() {
    let pipeline = AcaciaRenderPipeline::new();
    assert!(pipeline.validate().is_ok());
}

#[test]
fn valid_pipeline_validates() {
    let mut pipeline = AcaciaRenderPipeline::new();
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
    let mut pipeline = AcaciaRenderPipeline::new();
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
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(test_feature(
        "lighting",
        vec![PipelineSlot::Buffer("light_buffer".into())],
        vec![PipelineSlot::Color("hdr".into())],
    ));

    assert!(pipeline.validate().is_ok());
}

#[test]
fn validation_uses_the_selected_frame_output() {
    let mut pipeline = AcaciaRenderPipeline::new();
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
    let mut pipeline = AcaciaRenderPipeline::new();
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
    let mut pipeline = AcaciaRenderPipeline::new();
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
    let mut pipeline = AcaciaRenderPipeline::new();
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
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(test_feature("a", vec![], vec![]));
    pipeline.add_feature(test_feature("b", vec![], vec![]));
    assert_eq!(pipeline.feature_count(), 2);
    assert!(pipeline.remove_feature("a"));
    assert_eq!(pipeline.feature_count(), 1);
    assert!(!pipeline.remove_feature("a"));
}

#[test]
fn a_cloned_pipeline_is_edited_apart_from_its_source() {
    let mut pipeline = AcaciaRenderPipeline::new();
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
fn insert_feature_at_position() {
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(test_feature("a", vec![], vec![]));
    pipeline.add_feature(test_feature("c", vec![], vec![]));
    pipeline.insert_feature(1, test_feature("b", vec![], vec![]));

    let info = pipeline.feature_info();
    assert_eq!(info[0].id, "a");
    assert_eq!(info[1].id, "b");
    assert_eq!(info[2].id, "c");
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
        fn build(&self, _graph: &mut RenderGraph, _world: &World) {
            self.0.fetch_add(1, Ordering::SeqCst);
        }
    }

    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(Box::new(CountingFeature(counter.clone())));
    pipeline.add_feature(Box::new(CountingFeature(counter.clone())));

    let mut graph = RenderGraph::new(1920, 1080);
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
        fn build(&self, _graph: &mut RenderGraph, _world: &World) {
            self.counter.fetch_add(1, Ordering::SeqCst);
        }
    }

    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(Box::new(CountingFeature {
        id: "a",
        counter: counter.clone(),
    }));
    pipeline.add_feature(Box::new(CountingFeature {
        id: "b",
        counter: counter.clone(),
    }));
    pipeline.set_feature_enabled("b", false);

    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();
    pipeline.build_graph(&mut graph, &world);

    assert_eq!(counter.load(Ordering::SeqCst), 1);
}

#[test]
fn feature_info_reflects_state() {
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(test_feature("opaque", vec![], vec![PipelineSlot::Color("hdr".into())]));
    pipeline.set_feature_enabled("opaque", false);

    let info = pipeline.feature_info();
    assert_eq!(info.len(), 1);
    assert_eq!(info[0].id, "opaque");
    assert!(!info[0].enabled);
}

#[test]
fn feature_id_helpers_do_not_require_full_metadata() {
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(test_feature("a", vec![], vec![]));
    pipeline.add_feature(test_feature("b", vec![], vec![]));

    assert!(pipeline.has_feature("a"));
    assert_eq!(pipeline.feature_index("b"), Some(1));
    assert!(!pipeline.has_feature("missing"));
    assert_eq!(pipeline.feature_index("missing"), None);
}

#[test]
fn move_feature_reorders() {
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(test_feature("a", vec![], vec![]));
    pipeline.add_feature(test_feature("b", vec![], vec![]));
    pipeline.add_feature(test_feature("c", vec![], vec![]));
    pipeline.move_feature(0, 2);
    let info = pipeline.feature_info();
    assert_eq!(info[0].id, "b");
    assert_eq!(info[1].id, "c");
    assert_eq!(info[2].id, "a");
}

#[test]
fn move_feature_out_of_bounds_is_noop() {
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(test_feature("a", vec![], vec![]));
    pipeline.move_feature(0, 5);
    assert_eq!(pipeline.feature_count(), 1);
}

#[test]
fn move_feature_same_position_is_noop() {
    let mut pipeline = AcaciaRenderPipeline::new();
    pipeline.add_feature(test_feature("a", vec![], vec![]));
    pipeline.add_feature(test_feature("b", vec![], vec![]));
    pipeline.move_feature(1, 1);
    let info = pipeline.feature_info();
    assert_eq!(info[0].id, "a");
    assert_eq!(info[1].id, "b");
}

#[test]
fn kind_initializers_apply_to_existing_and_later_pipelines_once_per_registration() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn initialize(_pipeline: &mut AcaciaRenderPipeline) {
        CALLS.fetch_add(1, Ordering::SeqCst);
    }
    let mut renderers = CameraRenderers::default();
    renderers.insert_kind(CameraSourceKind::Camera2D, AcaciaRenderPipeline::new());
    renderers.register_kind_initializer(CameraSourceKind::Camera2D, initialize);
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
    renderers.register_kind_initializer(CameraSourceKind::Camera2D, initialize);
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
    renderers.insert_kind(CameraSourceKind::Camera3D, AcaciaRenderPipeline::new());
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
    renderers.insert_kind(CameraSourceKind::Camera2D, AcaciaRenderPipeline::new());
    assert_eq!(CALLS.load(Ordering::SeqCst), 3);
}
