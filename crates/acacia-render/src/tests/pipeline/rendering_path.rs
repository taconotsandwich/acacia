//! A pipeline shaped for the rendering path its renderer names.

use super::*;
use crate::{RenderingPath, RenderingPaths};

struct PathFeature {
    id: &'static str,
    paths: RenderingPaths,
    required_by: RenderingPaths,
}

impl RenderFeature for PathFeature {
    fn id(&self) -> &'static str {
        self.id
    }
    fn name(&self) -> &str {
        self.id
    }
    fn build(&self, _graph: &mut RenderGraph, _world: &World) {}
    fn rendering_paths(&self) -> RenderingPaths {
        self.paths
    }
    fn required_by(&self) -> RenderingPaths {
        self.required_by
    }
}

/// A pipeline of a feature on every path, one only deferred draws with, one
/// the deferred path needs, and one the Forward+ path needs.
fn pipeline() -> RenderPipeline {
    let deferred = RenderingPaths::only(RenderingPath::Deferred);
    let forward_plus = RenderingPaths::only(RenderingPath::ForwardPlus);
    let mut pipeline = RenderPipeline::new();
    for (id, paths, required_by) in [
        ("everywhere", RenderingPaths::ALL, RenderingPaths::NONE),
        ("deferred_extra", deferred, RenderingPaths::NONE),
        ("deferred_core", deferred, deferred),
        ("clusters", forward_plus, forward_plus),
    ] {
        pipeline.add_feature(Box::new(PathFeature {
            id,
            paths,
            required_by,
        }));
    }
    pipeline
}

fn enabled(pipeline: &RenderPipeline) -> Vec<&'static str> {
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
        pipeline.shape_for(RenderingPath::Forward),
        ["deferred_extra", "deferred_core", "clusters"]
    );
    assert_eq!(enabled(&pipeline), ["everywhere"]);
    // What is off already is not turned off again.
    pipeline.set_feature_enabled("everywhere", false);
    assert!(pipeline.shape_for(RenderingPath::Forward).is_empty());
}

#[test]
fn shaping_for_a_path_turns_on_the_features_it_needs() {
    let mut pipeline = pipeline();
    pipeline.shape_for(RenderingPath::ForwardPlus);
    assert_eq!(enabled(&pipeline), ["everywhere", "clusters"]);
    // The deferred path needs its core back, and nothing else it lost.
    assert_eq!(pipeline.shape_for(RenderingPath::Deferred), ["clusters"]);
    assert_eq!(enabled(&pipeline), ["everywhere", "deferred_core"]);
}
