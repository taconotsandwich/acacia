//! Live runtime state domain adapter registry for the Graph panel.
//!
//! Each graph domain that executes at runtime (animation, behavior, ...) maps
//! its own `acacia-inspection` capture records into [`GraphLiveReading`]
//! through an adapter registered in [`GRAPH_LIVE_ADAPTERS`] or dynamically in
//! [`GraphLiveAdapterRegistry`]. This crate stays domain-free and knows no
//! runtime payload format.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use acacia_graph::{GraphLiveContext, GraphLiveReading};
use acacia_inspection::InspectionSnapshot;
use uuid::Uuid;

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
