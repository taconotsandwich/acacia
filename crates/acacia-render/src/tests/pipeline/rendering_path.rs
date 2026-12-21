//! A pipeline shaped for the rendering path its renderer names.

use super::*;
use crate::{RenderingPath, RenderingPaths};

struct PathFeature {
    id: &'static str,
    paths: RenderingPaths,
    required_by: RenderingPaths,
}

impl AcaciaRenderFeature for PathFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &str {
        self.id
    }
    fn add_passes(&self, _graph: &mut crate::RenderGraph, _ctx: &crate::RenderGraphContext<'_>) {}
    fn rendering_paths(&self) -> RenderingPaths {
        self.paths
    }
}

impl crate::engine::NativeRenderFeature for PathFeature {
    fn required_by(&self) -> RenderingPaths {
        self.required_by
    }
}

/// A pipeline of a feature on every path, one only deferred draws with, one
/// the deferred path needs, and one the Forward+ path needs.
fn pipeline() -> AcaciaRenderer {
    let deferred = RenderingPaths::only(RenderingPath::Deferred);
    let forward_plus = RenderingPaths::only(RenderingPath::ForwardPlus);
    let mut pipeline = AcaciaRenderer::new();
    for (id, paths, required_by) in [
        ("everywhere", RenderingPaths::ALL, RenderingPaths::NONE),
        ("deferred_extra", deferred, RenderingPaths::NONE),
        ("deferred_core", deferred, deferred),
        ("clusters", forward_plus, forward_plus),
    ] {
        pipeline.add_feature(Box::new(PathFeature { id, paths, required_by }));
    }
    pipeline
}

fn enabled(pipeline: &AcaciaRenderer) -> Vec<&'static str> {
    pipeline
        .feature_info()
        .iter()
        .filter(|feature| feature.enabled)
        .map(|feature| feature.id)
        .collect()
}

#[test]
fn a_rendering_paths_set_holds_the_paths_added_to_it() {
    let set = RenderingPaths::only(RenderingPath::Forward).with(RenderingPath::Deferred);
    assert!(set.contains(RenderingPath::Forward));
    assert!(!set.contains(RenderingPath::ForwardPlus));
    assert!(set.contains(RenderingPath::Deferred));
    assert!(!RenderingPaths::NONE.contains(RenderingPath::Forward));
    assert!(RenderingPaths::ALL.contains(RenderingPath::ForwardPlus));
}

#[test]
fn shaping_for_a_path_turns_off_the_features_it_draws_without() {
    let mut pipeline = pipeline();
    assert_eq!(
        pipeline.shape_for(Some(RenderingPath::Forward)),
        ["deferred_extra", "deferred_core", "clusters"]
    );
    assert_eq!(enabled(&pipeline), ["everywhere"]);
    // What is off is not reported.
    pipeline.set_feature_enabled("deferred_extra", false);
    assert_eq!(
        pipeline.shape_for(Some(RenderingPath::Forward)),
        ["deferred_core", "clusters"]
    );
}

#[test]
fn shaping_for_a_path_turns_on_the_features_it_needs() {
    let mut pipeline = pipeline();
    pipeline.set_feature_enabled("clusters", false);
    pipeline.shape_for(Some(RenderingPath::ForwardPlus));
    assert_eq!(enabled(&pipeline), ["everywhere", "clusters"]);
}

#[test]
fn a_shape_follows_from_the_path_alone() {
    let mut pipeline = pipeline();
    pipeline.set_feature_enabled("deferred_core", false);
    pipeline.set_feature_enabled("clusters", false);
    let mut deferred = pipeline.clone();
    deferred.shape_for(Some(RenderingPath::Deferred));
    // The deferred path gets back all it lost on the forward one.
    pipeline.shape_for(Some(RenderingPath::Forward));
    assert!(pipeline.shape_for(Some(RenderingPath::Deferred)).is_empty());
    assert_eq!(enabled(&pipeline), enabled(&deferred));
    assert_eq!(enabled(&pipeline), ["everywhere", "deferred_extra", "deferred_core"]);
    // No path draws the enabled features.
    pipeline.shape_for(None);
    assert_eq!(enabled(&pipeline), ["everywhere", "deferred_extra"]);
}
