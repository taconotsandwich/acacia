use std::sync::Mutex;

use super::*;
use crate::frame_passes::FrameRenderGraph;

/// What the features built, in order: frame passes as `frame <id>`, an
/// output's passes as `output <id>`.
#[derive(Default)]
struct Builds(Mutex<Vec<String>>);

impl Resource for Builds {}

fn record(world: &World, build: String) {
    world.resource::<Builds>().0.lock().unwrap().push(build);
}

fn take_builds(world: &World) -> Vec<String> {
    std::mem::take(&mut *world.resource::<Builds>().0.lock().unwrap())
}

/// Adds a pass to the frame graph, and records what it builds.
struct FramePassFeature(&'static str);

impl crate::feature::AcaciaRenderFeature for FramePassFeature {
    fn id(&self) -> &'static str {
        self.0
    }

    fn name(&self) -> &str {
        self.0
    }

    fn add_frame_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            record(world, format!("frame {}", self.0));
            graph.add_pass(self.0, |_| {});
        });
    }

    fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |_graph, world| {
            record(world, format!("output {}", self.0));
        });
    }
}

impl crate::engine::NativeRenderFeature for FramePassFeature {}

fn pipeline_with(ids: &[&'static str]) -> AcaciaRenderer {
    let mut pipeline = AcaciaRenderer::new();
    for &id in ids {
        pipeline.add_feature(Box::new(FramePassFeature(id)));
    }
    pipeline
}

#[test]
fn a_frame_runs_the_frame_passes_of_every_pipeline_once_before_its_outputs() {
    let mut world = World::new();
    world.insert_resource(pipeline_with(&["shadows", "live"]));
    let renderer = AssetId::from_stable_name("driver.frame_passes.renderer");
    let mut renderers = CameraRenderers::default();
    renderers.insert(renderer, pipeline_with(&["shadows", "probes"]));
    renderers.insert_kind(CameraSourceKind::Camera2D, pipeline_with(&["lut", "live"]));
    world.insert_resource(renderers);
    world.insert_resource(Builds::default());
    let mut graph = RhiRenderGraph::new(64, 64);
    let target = frame_target();
    let settings = RenderTargetSettings {
        sample_count: 4,
        render_scale: 0.5,
        ..Default::default()
    };

    for _ in 0..2 {
        let mut frame = RenderFrame::begin(&mut world, &mut graph, &target, &settings);
        assert_eq!(
            take_builds(&world),
            ["frame shadows", "frame live", "frame probes", "frame lut"],
            "the frame passes of a feature in several pipelines are built once"
        );
        for output in [
            camera_output(1, CameraSourceKind::Camera3D, half(0.0)),
            RenderOutputDescriptor {
                renderer: Some(renderer),
                ..camera_output(2, CameraSourceKind::Camera3D, half(0.5))
            },
        ] {
            frame.render_output(&mut world, output);
        }
        assert_eq!(
            take_builds(&world),
            ["output shadows", "output live", "output shadows", "output probes"],
            "the outputs build no frame passes"
        );
    }

    // The frame graph spans the frame target at render scale, at one
    // sample, and keeps every pass though it has no output.
    let frame_graph = world.resource::<FrameRenderGraph>();
    let frame_graph = frame_graph.graph();
    assert_eq!(frame_graph.viewport_rect(), (0, 0, 32, 32));
    assert_eq!(frame_graph.native_output_rect(), (0, 0, 64, 64));
    assert_eq!(frame_graph.sample_count(), 1);
    assert_eq!(frame_graph.compile().unwrap().pass_order.len(), 4);
}

#[test]
fn frame_feature_availability_matches_live_authored_and_kind_traversal_before_begin() {
    let mut world = World::new();
    let mut live = pipeline_with(&["acacia::sky"]);
    assert!(live.set_feature_enabled("acacia::sky", false));
    world.insert_resource(live);
    assert!(!crate::frame_schedules_feature(&world, "acacia::sky"));

    let renderer = AssetId::from_stable_name("driver.frame_passes.availability");
    let mut renderers = CameraRenderers::default();
    renderers.insert(renderer, pipeline_with(&["acacia::sky"]));
    world.insert_resource(renderers);
    assert!(crate::frame_schedules_feature(&world, "acacia::sky"));
    let mut renderers = world.remove_resource::<CameraRenderers>().unwrap();
    let mut disabled = pipeline_with(&["acacia::sky"]);
    assert!(disabled.set_feature_enabled("acacia::sky", false));
    renderers.insert(renderer, disabled);
    renderers.insert_kind(CameraSourceKind::Camera3D, pipeline_with(&["acacia::sky"]));
    world.insert_resource(renderers);
    assert!(crate::frame_schedules_feature(&world, "acacia::sky"));

    // Shared frame hooks precede all outputs, including captures; output
    // flags do not suppress an active kind pipeline's frame hook.
    world.insert_resource(CurrentRenderCameraOutput {
        clear_mode: crate::CameraClearMode::DontClear,
        clears_color: false,
        clears_depth: false,
        draws_sky: false,
        environment_effects: crate::EnvironmentEffects::NONE,
        pre_exposure: 1.0,
        capture: true,
        motion_vectors: false,
        jitters: false,
    });
    assert!(crate::frame_schedules_feature(&world, "acacia::sky"));
    assert!(
        world
            .resource_mut::<CameraRenderers>()
            .kind_renderer_mut(CameraSourceKind::Camera3D)
            .unwrap()
            .set_feature_enabled("acacia::sky", false)
    );
    assert!(!crate::frame_schedules_feature(&world, "acacia::sky"));
    assert!(world.get_resource::<AcaciaRenderer>().is_some());
}
