//! Cross-crate engine helpers for `acacia-behavior` types, and the host that
//! runs the engine's native tasks inside the behavior runtime.

mod runtime;
#[cfg(feature = "native-scripts")]
mod seam;
mod set;
mod task;
mod world;

pub(crate) use runtime::NativeTaskRuntime;
#[cfg(feature = "native-scripts")]
pub use seam::BehaviorSeam;
#[cfg(feature = "native-scripts")]
pub(crate) use seam::{InstanceState, Operation, Progress};
pub use set::{NativeTaskBindError, NativeTaskBindings, NativeTaskSet};
pub use task::{NativeTask, NativeTaskContext, NativeTaskType};
pub use world::{TaskCommand, TaskWorld};

/// The identifier space engine tasks own. A typed task node whose task id
/// starts with it is native; game task types cannot use it.
pub(crate) const NATIVE_TASK_PREFIX: &str = "acacia.";

pub use crate::typed_task::{BehaviorTaskConfigReader, BehaviorTaskField, BehaviorTaskTypeError};
use crate::{BehaviorGraph, ExecutionId, GraphError, GraphSource, LeafRequirement, Region, RegionId, VmError};

/// The activation a runtime issued as `bits`.
pub const fn execution_from_bits(bits: u64) -> ExecutionId {
    ExecutionId::from_bits(bits)
}

/// The number the runtime issued for `execution`.
pub const fn execution_bits(execution: ExecutionId) -> u64 {
    execution.value()
}

/// Compile a [`BehaviorGraph`] from its runtime binary blob.
pub fn behavior_graph_from_runtime_bytes(bytes: &[u8]) -> Result<BehaviorGraph, GraphError> {
    BehaviorGraph::from_runtime_bytes(bytes)
}

/// The value of the C# `AgentBrainError` member a brain reports `error` as.
pub fn agent_brain_error_code(error: &VmError) -> u8 {
    match error {
        VmError::Busy => 2,
        VmError::InvalidDeltaTime => 6,
        VmError::InvalidTickRate { .. } => 7,
        VmError::WrongClock { .. } => 8,
        VmError::AlreadyStepped { .. } => 9,
        VmError::NotActive => 10,
        VmError::UnknownRegion(_) => 11,
        VmError::InactiveRegion(_) => 12,
        VmError::AmbiguousRegion(_) => 13,
        VmError::RegionNotFsm(_) => 14,
        VmError::UnknownState { .. } => 15,
        VmError::NotACondition(_)
        | VmError::NotWaitingForLeaf
        | VmError::NotWaitingForEvent
        | VmError::WrongLeafResultKind
        | VmError::NoOperation
        | VmError::InvalidStopCause(_)
        | VmError::RuntimeInvariant(_) => 16,
    }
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

#[cfg(test)]
#[path = "tests/engine/mod.rs"]
mod tests;
