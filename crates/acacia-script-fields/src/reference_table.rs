pub(crate) mod fingerprints;
pub mod mutation;
mod payload;
mod reload;
mod schema_api;
mod schema_graph;
mod schema_internal;
mod schema_network;
pub mod schema_types;
mod schema_validation;
mod table_api;
mod table_ops;
mod table_staging;
pub mod table_tail;
pub mod table_types;
pub mod types;
mod utilities;

/// Opaque handle to a managed object on the C# GC heap.
#[cfg(feature = "managed-data")]
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct GCHandle(pub u64);

mod network;
pub use network::errors::{DetachedReferenceGraphError, ReferenceFieldRemapError};
pub use network::field::ReferenceFieldStorage;
pub use network::graph::{
    DetachedReferenceGraph, DetachedReferenceGraphLimits, DetachedReferenceGraphNode, DetachedReferenceId,
};
pub use network::table::PreparedDetachedReferenceGraph;

#[cfg(test)]
#[path = "tests/reference_table/mod.rs"]
mod tests;
