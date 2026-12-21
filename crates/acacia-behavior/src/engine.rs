//! Cross-crate engine helpers for `acacia-behavior` types.

use crate::{BehaviorGraph, GraphError, GraphSource, LeafRequirement, Region, RegionId};

/// Compile a [`BehaviorGraph`] from its runtime binary blob.
pub fn behavior_graph_from_runtime_bytes(bytes: &[u8]) -> Result<BehaviorGraph, GraphError> {
    BehaviorGraph::from_runtime_bytes(bytes)
}

/// Optional authored-source mapping carried by `graph`.
pub fn behavior_graph_source(graph: &BehaviorGraph) -> Option<&GraphSource> {
    graph.source()
}

/// All compiled regions in `graph`.
pub fn behavior_graph_regions(graph: &BehaviorGraph) -> &[Region] {
    graph.regions()
}

/// Look up a compiled region by id.
pub fn behavior_graph_region(graph: &BehaviorGraph, id: RegionId) -> &Region {
    graph.region(id)
}

/// Look up a compiled region id by name.
pub fn behavior_graph_region_id(graph: &BehaviorGraph, name: &str) -> Option<RegionId> {
    graph.region_id(name)
}

/// All leaf requirements declared by `graph`.
pub fn behavior_graph_required_leaves(graph: &BehaviorGraph) -> &[LeafRequirement] {
    graph.required_leaves()
}
