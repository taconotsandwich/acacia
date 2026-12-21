use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::{EdgeId, GraphCommand, GraphElementId, GraphId, NodeId, PortId};

/// What the author targeted when opening a graph context menu.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum GraphContextTarget {
    Canvas { position: [f32; 2] },
    Node(NodeId),
    Edge(EdgeId),
    Port(PortId),
    Selection(Vec<GraphElementId>),
}

/// A domain-defined context menu entry offered for a [`GraphContextTarget`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphContextAction {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shortcut: Option<String>,
    pub enabled: bool,
}

/// The editor actions produced by executing a [`GraphContextAction`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GraphActionOutcome {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<GraphCommand>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open_asset: Option<AssetId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reveal_node: Option<(GraphId, NodeId)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl GraphActionOutcome {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_command(mut self, command: GraphCommand) -> Self {
        self.commands.push(command);
        self
    }

    pub fn with_commands(mut self, commands: impl IntoIterator<Item = GraphCommand>) -> Self {
        self.commands.extend(commands);
        self
    }

    pub fn with_open_asset(mut self, asset_id: AssetId) -> Self {
        self.open_asset = Some(asset_id);
        self
    }

    pub fn with_reveal_node(mut self, graph_id: GraphId, node_id: NodeId) -> Self {
        self.reveal_node = Some((graph_id, node_id));
        self
    }

    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }
}

/// Error returned when a graph domain rejects or fails a context action.
#[derive(Debug, thiserror::Error)]
pub enum GraphActionError {
    #[error("graph context action '{id}' is unknown")]
    UnknownAction { id: String },
    #[error("graph context action target is invalid: {reason}")]
    InvalidTarget { reason: String },
    #[error("graph context action is unsupported: {reason}")]
    Unsupported { reason: String },
    #[error("{0}")]
    Domain(#[source] Box<dyn std::error::Error + Send + Sync>),
}

#[cfg(test)]
#[path = "tests/action/mod.rs"]
mod tests;
