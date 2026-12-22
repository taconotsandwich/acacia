#[cfg(feature = "graph-authoring")]
pub mod authoring;
mod binary;
mod compile;
mod compiled;
mod source;

pub use compile::GraphError;
pub use source::GraphSource;

/// The one field of a compiled graph asset: the runtime bytes, in base64.
#[cfg(any(feature = "graph-authoring", feature = "native-scripts"))]
pub(crate) const RUNTIME_BYTES_FIELD: &str = "runtime_bytes_base64";

#[cfg(test)]
#[path = "../tests/graph/mod.rs"]
mod tests;
pub use compiled::{
    BehaviorGraph, BtNode, FsmRegion, FsmState, FsmTransition, LeafId, LeafRequirement, Region, RegionBody, RegionId,
    StateId,
};
