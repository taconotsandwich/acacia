//! Live runtime state model and domain adapter registry for the Graph panel.
//!
//! Each graph domain that executes at runtime (animation, behavior, ...) maps
//! its own `acacia-inspection` capture records into [`GraphLiveState`] through
//! an adapter registered in [`GRAPH_LIVE_ADAPTERS`]. This crate stays
//! domain-free and knows no runtime payload format.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_graph::{EdgeId, GraphDocument, NodeId};
use acacia_inspection::InspectionSnapshot;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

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
    pub pinned_target: Option<Uuid>,
    /// True when the chosen target runs a different graph revision than the
    /// open authored document; the overlay dims and shows a stale notice.
    pub stale: bool,
    pub running_revision: Option<u64>,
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

/// Open graph context supplied to a [`GraphLiveAdapter`] when decoding an
/// inspection capture.
pub struct GraphLiveContext<'a> {
    pub asset_id: AssetId,
    pub document: &'a GraphDocument,
}

/// Live state decoded by a domain adapter for one running entity.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GraphLiveTargetReading {
    pub entity: Uuid,
    pub running_revision: Option<u64>,
    pub stale: bool,
    pub nodes: BTreeMap<NodeId, GraphNodeLiveState>,
    pub edges: BTreeMap<EdgeId, GraphEdgeLiveState>,
    pub diagnostic: Option<String>,
}

/// All matching running entities decoded from one domain inspection snapshot.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct GraphLiveReading {
    pub authored_revision: Option<u64>,
    pub targets: Vec<GraphLiveTargetReading>,
}

/// Maps one graph domain's `acacia-inspection` capture into live overlay state.
///
/// Implemented in each domain's owning editor crate and registered into
/// [`GRAPH_LIVE_ADAPTERS`]. Engine-internal; not script API.
pub trait GraphLiveAdapter: Send + Sync {
    /// Graph document domain key handled by this adapter.
    fn graph_domain(&self) -> &'static str;

    /// `acacia-inspection` domain name to capture from the active session.
    fn inspection_domain(&self) -> &'static str;

    /// Decode `snapshot` against the open graph in `context`.
    fn map_snapshot(
        &self,
        context: &GraphLiveContext<'_>,
        snapshot: &InspectionSnapshot,
    ) -> Result<GraphLiveReading, String>;
}

/// Maps one graph domain's `acacia-inspection` capture into live overlay state
/// when registered dynamically at runtime (for example from a loaded plugin).
///
/// Every static [`GraphLiveAdapter`] implements this trait automatically.
pub trait DynamicGraphLiveAdapter: Send + Sync {
    /// Graph document domain key handled by this adapter.
    fn graph_domain(&self) -> &str;

    /// `acacia-inspection` domain name to capture from the active session.
    fn inspection_domain(&self) -> &str;

    /// Decode `snapshot` against the open graph in `context`.
    fn map_snapshot(
        &self,
        context: &GraphLiveContext<'_>,
        snapshot: &InspectionSnapshot,
    ) -> Result<GraphLiveReading, String>;
}

impl<T: GraphLiveAdapter + ?Sized> DynamicGraphLiveAdapter for T {
    fn graph_domain(&self) -> &str {
        GraphLiveAdapter::graph_domain(self)
    }

    fn inspection_domain(&self) -> &str {
        GraphLiveAdapter::inspection_domain(self)
    }

    fn map_snapshot(
        &self,
        context: &GraphLiveContext<'_>,
        snapshot: &InspectionSnapshot,
    ) -> Result<GraphLiveReading, String> {
        GraphLiveAdapter::map_snapshot(self, context, snapshot)
    }
}

struct StaticGraphLiveAdapter(&'static dyn GraphLiveAdapter);

impl DynamicGraphLiveAdapter for StaticGraphLiveAdapter {
    fn graph_domain(&self) -> &str {
        self.0.graph_domain()
    }

    fn inspection_domain(&self) -> &str {
        self.0.inspection_domain()
    }

    fn map_snapshot(
        &self,
        context: &GraphLiveContext<'_>,
        snapshot: &InspectionSnapshot,
    ) -> Result<GraphLiveReading, String> {
        self.0.map_snapshot(context, snapshot)
    }
}

/// Dynamic registry of live-state adapters stored per editor session.
///
/// Lookup resolves dynamically registered adapters first and falls back to the
/// static [`GRAPH_LIVE_ADAPTERS`] slice for compiled-in domain editors.
#[derive(Default)]
pub struct GraphLiveAdapterRegistry {
    adapters: BTreeMap<String, Arc<dyn DynamicGraphLiveAdapter>>,
}

impl fmt::Debug for GraphLiveAdapterRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphLiveAdapterRegistry")
            .field("domains", &self.adapters.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl GraphLiveAdapterRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, adapter: Arc<dyn DynamicGraphLiveAdapter>) -> Option<Arc<dyn DynamicGraphLiveAdapter>> {
        self.adapters.insert(adapter.graph_domain().to_owned(), adapter)
    }

    pub fn remove(&mut self, graph_domain: &str) -> Option<Arc<dyn DynamicGraphLiveAdapter>> {
        self.adapters.remove(graph_domain)
    }

    pub fn adapter_for_domain(&self, graph_domain: &str) -> Option<Arc<dyn DynamicGraphLiveAdapter>> {
        if let Some(adapter) = self.adapters.get(graph_domain) {
            return Some(Arc::clone(adapter));
        }
        live_adapter_for_domain(graph_domain)
            .map(|adapter| Arc::new(StaticGraphLiveAdapter(adapter)) as Arc<dyn DynamicGraphLiveAdapter>)
    }

    pub fn has_adapter(&self, graph_domain: &str) -> bool {
        self.adapters.contains_key(graph_domain) || has_live_adapter(graph_domain)
    }

    pub fn clear(&mut self) {
        self.adapters.clear();
    }

    pub fn len(&self) -> usize {
        self.adapters.len()
    }

    pub fn is_empty(&self) -> bool {
        self.adapters.is_empty()
    }
}

/// Engine-internal distributed slice of domain live-state adapters.
#[linkme::distributed_slice]
pub static GRAPH_LIVE_ADAPTERS: [&'static dyn GraphLiveAdapter];

/// Find the live adapter for `graph_domain`, independent of link order.
pub fn live_adapter_for_domain(graph_domain: &str) -> Option<&'static dyn GraphLiveAdapter> {
    let mut matches: Vec<&'static dyn GraphLiveAdapter> = GRAPH_LIVE_ADAPTERS
        .iter()
        .copied()
        .filter(|adapter| adapter.graph_domain() == graph_domain)
        .collect();
    matches.sort_by_key(|adapter| adapter.inspection_domain());
    matches.into_iter().next()
}

/// Whether any registered live adapter handles `graph_domain`.
pub fn has_live_adapter(graph_domain: &str) -> bool {
    live_adapter_for_domain(graph_domain).is_some()
}

/// Pick the debug target entity from `targets`:
/// 1. `pinned`, if it is present in `targets`;
/// 2. otherwise the first entity in `hierarchy_selection` that is in `targets`;
/// 3. otherwise the first entity in `targets`.
pub fn choose_debug_target(targets: &[Uuid], pinned: Option<Uuid>, hierarchy_selection: &[Uuid]) -> Option<Uuid> {
    if let Some(pinned) = pinned
        && targets.contains(&pinned)
    {
        return Some(pinned);
    }
    if let Some(selected) = hierarchy_selection
        .iter()
        .copied()
        .find(|entity| targets.contains(entity))
    {
        return Some(selected);
    }
    targets.first().copied()
}

/// Short human-readable fallback label for an entity UUID when no Hierarchy
/// node name is available.
pub fn short_entity_id(entity: Uuid) -> String {
    entity.to_string().chars().take(8).collect()
}

#[cfg(test)]
#[path = "tests/live.rs"]
mod tests;
