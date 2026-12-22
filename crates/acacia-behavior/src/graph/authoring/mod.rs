//! Behavior graphs as the editor authors them: the domain's schema, the task
//! catalog it reads from the weaver's manifest, and the compiler that lowers a
//! document to the bytes the runtime and `AgentBrain` load.

mod catalog;
mod compiler;
mod encode;
mod keys;
mod lower;
mod schema;

pub use catalog::{
    BEHAVIOR_TASK_MANIFEST_FILE, BehaviorTaskCatalog, BehaviorTaskChoices, BehaviorTaskClaim, BehaviorTaskField,
    BehaviorTaskFieldKind, BehaviorTaskManifestStatus, BehaviorTaskType, LeafCatalogEntry,
};
pub use compiler::{BEHAVIOR_GRAPH_ASSET_TYPE, BehaviorGraphCompiler, authored_revision};
pub use keys::{
    BEHAVIOR_GRAPH_COMPILER_VERSION, BEHAVIOR_GRAPH_DOMAIN_KEY, BEHAVIOR_GRAPH_DOMAIN_VERSION,
    BehaviorGraphDescriptorKeys, behavior_graph_domain,
};
pub use schema::BehaviorGraphSchema;

/// Schema version of the behavior task manifest read by the task catalog.
pub const BEHAVIOR_TASK_MANIFEST_SCHEMA: u32 = 0;

#[cfg(test)]
#[path = "../../tests/graph/authoring/mod.rs"]
pub(crate) mod tests;
