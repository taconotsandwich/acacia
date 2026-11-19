use std::collections::BTreeMap;
use std::path::PathBuf;

use acacia_graph::{
    EdgeId, GraphDocument, GraphEdge, GraphElementId, GraphEndpoint, GraphId, GraphNode, GraphPort,
    GraphSourceDocument, NodeId, PortCapacity, PortDirection, PortId, descriptor,
};

use super::*;
use crate::session::EditorCommandStatus;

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
#[path = "properties.rs"]
mod properties;
#[path = "schemas.rs"]
mod schemas;
