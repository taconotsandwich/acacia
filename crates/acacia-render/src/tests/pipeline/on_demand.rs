//! A feature drawn only for the later features that read what it makes.

use super::*;
use crate::{RenderingPath, RenderingPaths};

/// A prepass of `depth` and `normal`, drawn on demand on the forward paths.
struct Prepass;

impl AcaciaRenderFeature for Prepass {
    fn id(&self) -> &'static str {
        "prepass"
    }
    fn name(&self) -> &str {
        "prepass"
    }
    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Forward).with(RenderingPath::ForwardPlus)
    }
    fn drawn_on_demand(&self) -> bool {
        true
    }
}

impl crate::engine::NativeRenderFeature for Prepass {
    fn produces(&self) -> Vec<PipelineSlot> {
        vec![depth(), normal()]
    }
}

fn depth() -> PipelineSlot {
    PipelineSlot::Depth("depth".into())
}

fn normal() -> PipelineSlot {
    PipelineSlot::Color("normal".into())
}

/// The prepass, a copy of the depth before the opaque pass that also makes
/// it, and an effect reading the normals after it.
fn pipeline() -> AcaciaRenderer {
    pipeline_after(AcaciaRenderer::new())
}

/// [`pipeline`] after the features of `pipeline`.
fn pipeline_after(mut pipeline: AcaciaRenderer) -> AcaciaRenderer {
    pipeline.add_feature(Box::new(Prepass));
    pipeline.add_feature(test_feature(
        "depth_copy",
        vec![depth()],
        vec![PipelineSlot::Color("depth_linear".into())],
    ));
    pipeline.add_feature(test_feature("opaque", vec![], vec![depth()]));
    pipeline.add_feature(test_feature("effect", vec![normal()], vec![]));
    pipeline
}

fn drawn(pipeline: &AcaciaRenderer) -> Vec<&'static str> {
    pipeline
        .feature_info()
        .iter()
        .filter(|feature| feature.enabled)
        .map(|feature| feature.id)
        .collect()
}

#[test]
fn a_feature_drawn_on_demand_draws_for_a_later_one_that_reads_what_it_makes() {
    let mut pipeline = pipeline();
    pipeline.set_feature_enabled("depth_copy", false);
    pipeline.shape_for(Some(RenderingPath::Forward));
    assert_eq!(drawn(&pipeline), ["prepass", "opaque", "effect"]);
    assert!(pipeline.validate().is_ok());
}

#[test]
fn a_feature_drawn_on_demand_draws_for_a_slot_nothing_before_the_reader_makes() {
    let mut pipeline = pipeline();
    pipeline.set_feature_enabled("effect", false);
    pipeline.shape_for(Some(RenderingPath::Forward));
    // The opaque pass makes the depth too, but only after the copy reads it.
    assert_eq!(drawn(&pipeline), ["prepass", "depth_copy", "opaque"]);
    assert!(pipeline.validate().is_ok());
}

#[test]
fn a_feature_drawn_on_demand_does_not_draw_unasked() {
    let mut pipeline = pipeline();
    pipeline.set_feature_enabled("depth_copy", false);
    pipeline.set_feature_enabled("effect", false);
    // Nor is it reported as a feature the path draws without.
    assert!(pipeline.shape_for(Some(RenderingPath::Forward)).is_empty());
    assert_eq!(drawn(&pipeline), ["opaque"]);
}

#[test]
fn a_feature_drawn_on_demand_draws_only_on_its_paths() {
    let mut pipeline = pipeline();
    pipeline.shape_for(Some(RenderingPath::Deferred));
    assert_eq!(drawn(&pipeline), ["depth_copy", "opaque", "effect"]);
}

#[test]
fn a_feature_drawn_on_demand_does_not_draw_for_what_an_earlier_feature_makes() {
    let mut gbuffer = AcaciaRenderer::new();
    gbuffer.add_feature(test_feature("gbuffer", vec![], vec![depth(), normal()]));
    let mut pipeline = pipeline_after(gbuffer);
    pipeline.shape_for(Some(RenderingPath::Forward));
    assert_eq!(drawn(&pipeline), ["gbuffer", "depth_copy", "opaque", "effect"]);
}
