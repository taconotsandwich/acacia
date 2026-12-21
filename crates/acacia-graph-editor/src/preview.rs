//! Dynamic node-preview provider contract and registry for open graph sessions.
//!
//! Each graph domain that computes inline previews (shader textures, curve
//! summaries, ...) registers a [`GraphNodePreviewProvider`] in
//! [`GraphNodePreviewRegistry`]. This crate remains domain-free and stores no
//! GPU or rendering resources.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_graph::{DescriptorRef, NodeId};
use serde::{Deserialize, Serialize};

use crate::GraphSessionId;

/// Context describing one node whose inline preview is requested.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GraphNodePreviewRequest {
    pub session: GraphSessionId,
    pub asset_id: AssetId,
    pub node: NodeId,
    pub node_kind: DescriptorRef,
}

/// Preview payload returned for a single node.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
#[non_exhaustive]
pub enum GraphNodePreviewPayload {
    Pending,
    Rgba8 { width: u32, height: u32, pixels: Vec<u8> },
    Summary { text: String, detail: String },
    Unavailable,
}

/// Preview answer pairing one node id with its current preview payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphNodePreviewAnswer {
    pub node: NodeId,
    pub payload: GraphNodePreviewPayload,
}

/// Computes inline node previews for one graph domain.
pub trait GraphNodePreviewProvider: Send + Sync {
    /// Graph document domain key handled by this provider.
    fn graph_domain(&self) -> &str;

    /// Compute or return the current preview state for `request`.
    fn preview(&self, request: &GraphNodePreviewRequest) -> GraphNodePreviewAnswer;
}

/// Dynamic registry of [`GraphNodePreviewProvider`] instances keyed by graph
/// domain. Cleared whenever the editor resets its project.
#[derive(Default)]
pub struct GraphNodePreviewRegistry {
    providers: BTreeMap<String, Arc<dyn GraphNodePreviewProvider>>,
}

impl fmt::Debug for GraphNodePreviewRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GraphNodePreviewRegistry")
            .field("domains", &self.providers.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl GraphNodePreviewRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(
        &mut self,
        provider: Arc<dyn GraphNodePreviewProvider>,
    ) -> Option<Arc<dyn GraphNodePreviewProvider>> {
        self.providers.insert(provider.graph_domain().to_owned(), provider)
    }

    pub fn remove(&mut self, graph_domain: &str) -> Option<Arc<dyn GraphNodePreviewProvider>> {
        self.providers.remove(graph_domain)
    }

    pub fn provider_for_domain(&self, graph_domain: &str) -> Option<Arc<dyn GraphNodePreviewProvider>> {
        self.providers.get(graph_domain).cloned()
    }

    pub fn clear(&mut self) {
        self.providers.clear();
    }

    pub fn len(&self) -> usize {
        self.providers.len()
    }

    pub fn is_empty(&self) -> bool {
        self.providers.is_empty()
    }
}

#[cfg(test)]
#[path = "tests/preview.rs"]
mod tests;
