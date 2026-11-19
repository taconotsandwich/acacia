#[cfg(feature = "graph-authoring")]
pub mod authoring;
mod binary;
mod compile;
mod compiled;
mod source;

pub use compile::GraphError;
pub use source::GraphSource;

#[cfg(test)]
#[path = "../tests/graph/mod.rs"]
mod tests;
pub use compiled::{
    BehaviorGraph, BtNode, FsmRegion, FsmState, FsmTransition, LeafId, LeafRequirement, Region,
    RegionBody, RegionId, StateId,
};
