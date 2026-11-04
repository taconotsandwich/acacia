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
    BEHAVIOR_TASK_MANIFEST_FILE, BehaviorLeafEntry, BehaviorTaskCatalog, BehaviorTaskChoices,
    BehaviorTaskClaim, BehaviorTaskField, BehaviorTaskFieldKind, BehaviorTaskManifestStatus,
    BehaviorTaskType,
};
pub use compiler::{BehaviorGraphCompiler, authored_revision};
pub use keys::{
    BEHAVIOR_GRAPH_COMPILER_VERSION, BEHAVIOR_GRAPH_DOMAIN_KEY, BEHAVIOR_GRAPH_DOMAIN_VERSION,
    BehaviorGraphDescriptorKeys, behavior_graph_domain,
};
pub use schema::BehaviorGraphSchema;

#[cfg(test)]
#[path = "../../tests/graph/authoring/mod.rs"]
mod tests;
