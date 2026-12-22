use acacia_render::engine::RhiRenderGraph;

use super::*;

/// A stand-in for the opaque pass: draws the scene colour and depth the
/// water reads.
struct Opaque;

impl AcaciaRenderFeature for Opaque {
    fn id(&self) -> &'static str {
        "acacia::opaque"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::Opaques)
    }

    fn name(&self) -> &str {
        "Opaque"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            let settings = RenderTargetSettings::default();
            graph.add_pass("opaque", |builder| {
                builder.write_color(COLOR_TARGET, settings.hdr_format);
                builder.write_depth(DEPTH_TARGET, settings.depth_format);
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for Opaque {}

fn feature_ids(world: &World) -> Vec<&'static str> {
    world
        .resource::<FramePipeline>()
        .feature_info()
        .iter()
        .map(|feature| feature.id)
        .collect()
}

fn pass_count(world: &World) -> usize {
    let mut graph = RhiRenderGraph::new(64, 64);
    world.resource::<FramePipeline>().build_graph(&mut graph, world);
    graph.pass_count()
}

#[test]
fn the_water_pass_stays_in_the_pipeline_and_draws_while_there_is_water() {
    let mut world = World::new();
    let mut pipeline = FramePipeline::new();
    pipeline.add_feature(Box::new(Opaque));
    world.insert_resource(pipeline);
    let drawn = Arc::new(AtomicBool::new(true));

    add_water_feature(&mut world, &drawn);
    let placed = feature_ids(&world);
    assert_eq!(placed, ["acacia::opaque", WATER_FEATURE_ID]);
    assert_eq!(pass_count(&world), 3, "the opaque pass, the scene copy and the water");

    drawn.store(false, Ordering::Relaxed);
    add_water_feature(&mut world, &drawn);
    assert_eq!(feature_ids(&world), placed);
    assert_eq!(pass_count(&world), 1, "only the opaque pass");

    drawn.store(true, Ordering::Relaxed);
    add_water_feature(&mut world, &drawn);
    assert_eq!(feature_ids(&world), placed);
    assert_eq!(pass_count(&world), 3);
}

#[test]
fn a_pipeline_without_an_opaque_scene_gets_no_water_pass() {
    let mut world = World::new();
    world.insert_resource(FramePipeline::new());

    add_water_feature(&mut world, &Arc::new(AtomicBool::new(true)));

    assert!(feature_ids(&world).is_empty());
}
