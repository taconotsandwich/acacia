//! Inline node-preview request, payload, answer, and provider contract for
//! authored graph domains.

use acacia_api_desc::DescriptorRef;
use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::{GraphSessionId, NodeId};

/// Context describing one node whose inline preview is requested.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphNodePreviewRequest {
    pub session: GraphSessionId,
    pub asset_id: AssetId,
    pub node: NodeId,
    #[serde(with = "crate::descriptor::descriptor_ref_serde")]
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
    Failed { message: String },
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

#[cfg(test)]
#[path = "tests/preview.rs"]
mod tests;
