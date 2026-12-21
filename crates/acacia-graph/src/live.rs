//! Live runtime overlay model and plugin adapter contract for authored graph
//! domains.

use std::collections::BTreeMap;

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{EdgeId, GraphDocument, NodeId};

/// Notice shown when the running game executes a different revision than the
/// graph document currently open in the editor.
pub const STALE_GRAPH_MESSAGE: &str = "The running game uses an older version of this graph.";

/// Execution status of one node during live inspection.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GraphLiveStatus {
    #[default]
    Inactive,
    Active,
    Succeeded,
    Failed,
}

impl GraphLiveStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Active => "active",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }
}

/// Live overlay data for one authored node.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphNodeLiveState {
    pub status: GraphLiveStatus,
    /// Normalized progress in `0.0..=1.0`, if the node reports one.
    pub progress: Option<f32>,
    /// Short live summary text (such as current state, clip time, or leaf).
    pub value: Option<String>,
    /// Optional runtime diagnostic associated with this node.
    pub diagnostic: Option<String>,
}

/// Live overlay data for one authored edge (such as an active transition).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphEdgeLiveState {
    pub active: bool,
    /// Normalized transition progress in `0.0..=1.0`, if any.
    pub progress: Option<f32>,
}

/// One running entity executing the currently open graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphLiveTarget {
    pub entity: Uuid,
    pub label: String,
}

/// Complete live runtime state projected onto the Graph panel and returned by
/// the `Graph.LiveState` route.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphLiveState {
    /// True when Play or remote inspection is active and the open graph's
    /// domain has a registered live adapter.
    pub active: bool,
    /// Frame number reported by the inspection snapshot.
    pub frame: u64,
    /// Running entities executing the open graph, in deterministic order.
    pub targets: Vec<GraphLiveTarget>,
    /// The entity whose live state is reflected in `nodes` and `edges`.
    pub target: Option<Uuid>,
    /// Explicit debug-target pin set by the user, or `None` for automatic
    /// selection (Hierarchy selection if running this graph, else first).
    #[serde(alias = "pinnedTarget")]
    pub pinned_target: Option<Uuid>,
    /// True when the chosen target runs a different graph revision than the
    /// open authored document; the overlay dims and shows a stale notice.
    pub stale: bool,
    #[serde(alias = "runningRevision")]
    pub running_revision: Option<u64>,
    #[serde(alias = "authoredRevision")]
    pub authored_revision: Option<u64>,
    pub nodes: BTreeMap<NodeId, GraphNodeLiveState>,
    pub edges: BTreeMap<EdgeId, GraphEdgeLiveState>,
    pub diagnostic: Option<String>,
}

impl GraphLiveState {
    /// Empty inactive state used outside Play/remote inspection or when no
    /// graph with a live adapter is open.
    pub fn inactive() -> Self {
        Self::default()
    }
}

/// Open graph context supplied to a live adapter when decoding an inspection
/// capture.
pub struct GraphLiveContext<'a> {
    pub asset_id: AssetId,
    pub document: &'a GraphDocument,
}

/// Authored graph identity and revision attached to a live inspection record.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GraphLiveRevision {
    pub graph: Uuid,
    pub revision: u64,
}

/// One inspection record delivered to a plugin [`GraphLiveAdapter`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphLiveRecord {
    pub entity: Uuid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graph_revision: Option<GraphLiveRevision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_node: Option<Uuid>,
    #[serde(default)]
    pub payload: Vec<u8>,
}

/// Inspection capture delivered to a plugin [`GraphLiveAdapter`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphLiveSnapshot {
    pub session: Uuid,
    pub domain: String,
    pub frame: u64,
    #[serde(default)]
    pub records: Vec<GraphLiveRecord>,
}

/// Live state decoded by a domain adapter for one running entity.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphLiveTargetReading {
    pub entity: Uuid,
    pub running_revision: Option<u64>,
    pub stale: bool,
    pub nodes: BTreeMap<NodeId, GraphNodeLiveState>,
    pub edges: BTreeMap<EdgeId, GraphEdgeLiveState>,
    pub diagnostic: Option<String>,
}

/// All matching running entities decoded from one domain inspection snapshot.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphLiveReading {
    pub authored_revision: Option<u64>,
    pub targets: Vec<GraphLiveTargetReading>,
}

/// Maps one graph domain's runtime inspection capture into live overlay state.
pub trait GraphLiveAdapter: Send + Sync {
    /// Graph document domain key handled by this adapter.
    fn graph_domain(&self) -> &str;

    /// Runtime inspection domain name to capture from the active session.
    fn inspection_domain(&self) -> &str;

    /// Decode `snapshot` against the open graph in `context`.
    fn map_snapshot(
        &self,
        context: &GraphLiveContext<'_>,
        snapshot: &GraphLiveSnapshot,
    ) -> Result<GraphLiveReading, Box<dyn std::error::Error + Send + Sync>>;
}

#[cfg(test)]
#[path = "tests/live.rs"]
mod tests;
