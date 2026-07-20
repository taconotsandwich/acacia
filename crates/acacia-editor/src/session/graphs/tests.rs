use std::collections::BTreeMap;
use std::path::PathBuf;

use acacia_graph::{
    descriptor, EdgeId, GraphDocument, GraphEdge, GraphElementId, GraphEndpoint, GraphId,
    GraphNode, GraphPort, GraphSourceDocument, NodeId, PortCapacity, PortDirection, PortId,
};

use super::*;
use crate::session::EditorCommandStatus;

#[path = "tests/clipboard.rs"]
mod clipboard;
#[path = "tests/connections.rs"]
mod connections;
#[path = "tests/properties.rs"]
mod properties;
