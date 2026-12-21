use std::collections::BTreeMap;
use std::path::PathBuf;

use acacia_core::{PortCapacity, PortDirection};
use acacia_graph::{
    EdgeId, GraphDocument, GraphEdge, GraphElementId, GraphEndpoint, GraphId, GraphNode, GraphPort,
    GraphSourceDocument, NodeId, PortId, descriptor,
};

use super::*;
use acacia_editor::session::EditorCommandStatus;

#[path = "blanks.rs"]
mod blanks;
#[path = "clipboard.rs"]
mod clipboard;
#[path = "connections.rs"]
mod connections;
#[path = "document.rs"]
mod document;
#[path = "empty_domain.rs"]
mod empty_domain;
#[path = "hierarchy.rs"]
mod hierarchy;
#[path = "lists.rs"]
mod lists;
#[path = "multi_session.rs"]
mod multi_session;
#[path = "properties.rs"]
mod properties;
#[path = "schemas.rs"]
mod schemas;

mod previews;

mod project_replacement;
