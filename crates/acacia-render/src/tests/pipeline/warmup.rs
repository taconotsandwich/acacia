use super::*;
use crate::{
    CurrentPipelineWarmTarget, FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, FrameTargetKind, PassKind, RenderTargetSettings,
    ResourceSizing,
};
use acacia_gpu::GpuTextureId;
use acacia_rhi::TextureFormat;
use std::sync::{Arc, Mutex};

const HDR: TextureFormat = TextureFormat::Rgba16Float;
const POST: TextureFormat = TextureFormat::Rgba32Float;
const DEPTH: TextureFormat = TextureFormat::Depth32Float;

type Declaration = fn(&mut RhiRenderGraph);

#[derive(Clone, Default)]
struct Observations {
    built: Arc<Mutex<Vec<&'static str>>>,
    warmed: Arc<Mutex<Vec<(&'static str, CurrentPipelineWarmTarget)>>>,
}

struct ObservedFeature {
    id: &'static str,
    declare: Declaration,
    observations: Observations,
}

impl AcaciaRenderFeature for ObservedFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn name(&self) -> &str {
        self.id
    }

    fn add_passes(&self, graph: &mut crate::RenderGraph, ctx: &crate::RenderGraphContext<'_>) {
        let _ = crate::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            self.observations.built.lock().unwrap().push(self.id);
            (self.declare)(graph);
        });
    }
}

impl crate::engine::NativeRenderFeature for ObservedFeature {
    fn warm(&self, world: &World, _path: RenderingPath) -> Result<(), crate::PipelineWarmupError> {
        let target = (*world.resource::<CurrentPipelineWarmTarget>()).clone();
        self.observations.warmed.lock().unwrap().push((self.id, target));
        Ok(())
    }
}

fn pipeline(declarations: &[(&'static str, Declaration)]) -> (AcaciaRenderer, Observations) {
    let observations = Observations::default();
    let mut pipeline = AcaciaRenderer::new();
    for &(id, declare) in declarations {
        pipeline.add_feature(Box::new(ObservedFeature {
            id,
            declare,
            observations: observations.clone(),
        }));
    }
    (pipeline, observations)
}

fn world() -> World {
    let mut world = World::new();
    world.insert_resource(RenderTargetSettings {
        hdr_format: HDR,
        depth_format: DEPTH,
        sample_count: 4,
        ..Default::default()
    });
    world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Test,
        GpuTextureId::PLACEHOLDER,
        64,
        64,
        TextureFormat::Rgba8UnormSrgb,
    ));
    world
}

fn geometry(graph: &mut RhiRenderGraph) {
    graph.add_pass("opaque", |builder| {
        builder.write_color("hdr", HDR);
        builder.write_depth("depth", DEPTH);
    });
}

fn post(graph: &mut RhiRenderGraph) {
    graph.add_pass("post", |builder| {
        let scene = builder.read_scene_color();
        builder.write_color_sized(
            "post_hdr",
            POST,
            ResourceSizing::Matching {
                resource: scene,
                scale: 1.0,
            },
        );
        builder.publish_scene_color("post_hdr");
    });
}

fn output(graph: &mut RhiRenderGraph) {
    graph.add_pass("present", |builder| {
        builder.read_scene_color();
        builder.write_to(FRAME_TARGET_GRAPH_OUTPUT);
    });
}

fn discarded(graph: &mut RhiRenderGraph) {
    graph.add_compute_pass("discarded", |builder| {
        builder.read_scene_color();
    });
}

#[test]
fn warm_keeps_multisampled_geometry_and_its_scene_input() {
    let (pipeline, observations) = pipeline(&[("geometry", geometry), ("output", output)]);
    let mut world = world();

    pipeline.warm(&mut world).unwrap();

    let warmed = observations.warmed.lock().unwrap();
    assert_eq!(warmed.len(), 2);
    assert_eq!((warmed[0].0, warmed[1].0), ("geometry", "output"));
    let geometry = &warmed[0].1;
    assert_eq!((geometry.format, geometry.sample_count), (HDR, 4));
    assert_eq!(geometry.passes.len(), 1);
    let opaque = geometry.pass("opaque").unwrap();
    assert_eq!(opaque.kind, PassKind::Render);
    assert_eq!(opaque.colors, [(HDR, 4)]);
    assert_eq!(opaque.depth, Some((DEPTH, 4)));
    let output = &warmed[1].1;
    assert_eq!((output.format, output.sample_count), (HDR, 4));
    assert!(output.reads("hdr"));
    assert!(world.get_resource::<CurrentPipelineWarmTarget>().is_none());
}

#[test]
fn warm_uses_the_published_single_sample_scene_for_downstream_features() {
    let (pipeline, observations) = pipeline(&[("geometry", geometry), ("post", post), ("output", output)]);
    let mut world = world();

    pipeline.warm(&mut world).unwrap();

    let warmed = observations.warmed.lock().unwrap();
    assert_eq!(warmed.len(), 3);
    assert_eq!(
        warmed.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        ["geometry", "post", "output"]
    );
    let post = &warmed[1].1;
    assert_eq!((post.format, post.sample_count), (HDR, 4));
    let pass = post.pass("post").unwrap();
    assert_eq!(pass.kind, PassKind::Render);
    assert_eq!(pass.reads, ["hdr"]);
    assert_eq!(pass.colors, [(POST, 1)]);
    assert_eq!(pass.depth, None);
    let output = &warmed[2].1;
    assert_eq!((output.format, output.sample_count), (POST, 1));
    assert!(output.reads("post_hdr"));
    assert!(!output.reads("hdr"));
}

#[test]
fn warm_skips_a_feature_whose_declared_pass_is_pruned() {
    let (pipeline, observations) = pipeline(&[("geometry", geometry), ("discarded", discarded), ("output", output)]);
    let mut world = world();

    pipeline.warm(&mut world).unwrap();

    assert_eq!(*observations.built.lock().unwrap(), ["geometry", "discarded", "output"]);
    let warmed = observations.warmed.lock().unwrap();
    assert_eq!(
        warmed.iter().map(|entry| entry.0).collect::<Vec<_>>(),
        ["geometry", "output"]
    );
    assert!(warmed.iter().all(|entry| entry.1.pass("discarded").is_none()));
}

#[test]
fn warming_before_a_frame_target_is_attached_uses_the_graph_output() {
    let mut world = World::new();
    let (pipeline, observations) = pipeline(&[("composite", |graph| {
        graph.add_pass("composite", |pass| {
            pass.write_to(FRAME_TARGET_GRAPH_OUTPUT);
        });
    })]);
    pipeline
        .warm(&mut world)
        .expect("scene preparation before viewport attachment");
    assert_eq!(observations.warmed.lock().unwrap().len(), 1);
}
