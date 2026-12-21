use acacia_render::engine::{NativeRenderFeature, RhiRenderGraph};
use acacia_render::feature::AcaciaRenderFeature;

use super::*;

const OPAQUE_FEATURE_ID: &str = "acacia::opaque";
const IMMEDIATE_DEPTH_FEATURE_ID: &str = "acacia::immediate_depth";
const TEMPORAL_AA_FEATURE_ID: &str = "acacia::temporal_anti_aliasing";
const TONEMAP_FEATURE_ID: &str = "acacia::tonemap";
const COMPOSITE_FEATURE_ID: &str = "acacia::composite";

/// A stand-in for the built-in feature `id`, drawing at its event and order.
struct TestFeature {
    id: &'static str,
}

impl AcaciaRenderFeature for TestFeature {
    fn id(&self) -> &'static str {
        self.id
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(match self.id {
            OPAQUE_FEATURE_ID => RenderPassEvent::Opaques,
            IMMEDIATE_DEPTH_FEATURE_ID => RenderPassEvent::AfterTransparents,
            TEMPORAL_AA_FEATURE_ID | TONEMAP_FEATURE_ID => RenderPassEvent::PostProcessing,
            COMPOSITE_FEATURE_ID => RenderPassEvent::Composite,
            other => panic!("no stand-in for {other}"),
        })
    }

    fn order(&self) -> i32 {
        match self.id {
            IMMEDIATE_DEPTH_FEATURE_ID => 400,
            TONEMAP_FEATURE_ID => 500,
            _ => 0,
        }
    }

    fn name(&self) -> &str {
        self.id
    }

    fn add_passes(&self, _graph: &mut acacia_render::RenderGraph, _ctx: &acacia_render::RenderGraphContext<'_>) {}
}

impl acacia_render::engine::NativeRenderFeature for TestFeature {}

#[test]
fn feature_declares_depth_and_color_slots() {
    let feature = AcaciaLineRenderFeature::new();

    assert_eq!(feature.id(), LINE_RENDER_FEATURE_ID);
    assert_eq!(feature.target(), LINE_COLOR_TARGET);
    assert!(feature.requires().is_empty());
    assert_eq!(
        feature.produces(),
        vec![
            PipelineSlot::Color(LINE_COLOR_TARGET.to_string()),
            PipelineSlot::Depth(LINE_DEPTH_TARGET.to_string()),
        ]
    );
}

#[test]
fn feature_builds_color_and_depth_attachments() {
    let world = World::new();
    let mut graph = RhiRenderGraph::new(64, 64);

    acacia_render::engine::run_feature_passes(&AcaciaLineRenderFeature::new(), &mut graph, &world);

    assert_eq!(graph.pass_count(), 1);
    assert!(graph.has_resource(LINE_COLOR_TARGET));
    assert!(graph.has_resource(LINE_DEPTH_TARGET));
}

#[test]
fn registration_inserts_before_tonemap() {
    let mut world = World::new();
    world.insert_resource(LineRenderTarget::default());
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(TestFeature { id: OPAQUE_FEATURE_ID }));
    pipeline.add_feature(Box::new(TestFeature { id: TONEMAP_FEATURE_ID }));
    pipeline.add_feature(Box::new(TestFeature {
        id: COMPOSITE_FEATURE_ID,
    }));
    world.insert_resource(pipeline);

    ensure_line_render_feature(&mut world);

    let info = world.resource::<AcaciaRenderer>().feature_info();
    let ids: Vec<_> = info.iter().map(|feature| feature.id).collect();
    assert_eq!(
        ids,
        vec![
            OPAQUE_FEATURE_ID,
            LINE_RENDER_FEATURE_ID,
            TONEMAP_FEATURE_ID,
            COMPOSITE_FEATURE_ID
        ]
    );
}

#[test]
fn registration_inserts_before_temporal_aa() {
    let mut world = World::new();
    world.insert_resource(LineRenderTarget::default());
    let mut pipeline = AcaciaRenderer::new();
    for id in [
        OPAQUE_FEATURE_ID,
        TEMPORAL_AA_FEATURE_ID,
        TONEMAP_FEATURE_ID,
        COMPOSITE_FEATURE_ID,
    ] {
        pipeline.add_feature(Box::new(TestFeature { id }));
    }
    world.insert_resource(pipeline);

    ensure_line_render_feature(&mut world);

    // The resolve publishes the scene colour tone mapping reads: lines
    // drawn into `hdr` after it would not reach the screen.
    let info = world.resource::<AcaciaRenderer>().feature_info();
    let ids: Vec<_> = info.iter().map(|feature| feature.id).collect();
    assert_eq!(
        ids,
        vec![
            OPAQUE_FEATURE_ID,
            LINE_RENDER_FEATURE_ID,
            TEMPORAL_AA_FEATURE_ID,
            TONEMAP_FEATURE_ID,
            COMPOSITE_FEATURE_ID
        ]
    );
}

#[test]
fn registration_draws_after_the_depth_tested_gizmos() {
    let mut world = World::new();
    world.insert_resource(LineRenderTarget::default());
    let mut pipeline = AcaciaRenderer::new();
    for id in [TONEMAP_FEATURE_ID, IMMEDIATE_DEPTH_FEATURE_ID, OPAQUE_FEATURE_ID] {
        pipeline.add_feature(Box::new(TestFeature { id }));
    }
    world.insert_resource(pipeline);

    ensure_line_render_feature(&mut world);

    let info = world.resource::<AcaciaRenderer>().feature_info();
    let ids: Vec<_> = info.iter().map(|feature| feature.id).collect();
    assert_eq!(
        ids,
        vec![
            OPAQUE_FEATURE_ID,
            IMMEDIATE_DEPTH_FEATURE_ID,
            LINE_RENDER_FEATURE_ID,
            TONEMAP_FEATURE_ID
        ]
    );
}

#[test]
fn registration_is_idempotent() {
    let mut world = World::new();
    world.insert_resource(LineRenderTarget::default());
    world.insert_resource(AcaciaRenderer::new());

    ensure_line_render_feature(&mut world);
    ensure_line_render_feature(&mut world);

    assert_eq!(world.resource::<AcaciaRenderer>().feature_count(), 1);
}

#[test]
fn standalone_line_pipeline_validates() {
    let mut pipeline = AcaciaRenderer::new();
    pipeline.add_feature(Box::new(AcaciaLineRenderFeature::new()));

    assert!(pipeline.validate().is_ok());
}
