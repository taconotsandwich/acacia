//! Build/import-side construction and deterministic encoding for GraphView assets.
//!
//! Runtime targets must depend on `acacia-graph-view`, not this crate. Keeping
//! the mutable snapshot DTOs and encoder here makes the player-side asset
//! decode-only even when graph visualization is enabled.

#![forbid(unsafe_code)]

use acacia_core::Asset;
pub use acacia_graph_view::{
    GraphView, GraphViewEdgeId, GraphViewGraphId, GraphViewGroupId, GraphViewNodeId,
    GraphViewNoteId, GraphViewPortCapacity, GraphViewPortDirection, GraphViewPortId,
    GraphViewVariableId, GraphViewVariableScope,
};
use acacia_graph_view::{
    GraphViewDecodeError, RawGraphView, RawGraphViewDescriptor, RawGraphViewEdge,
    RawGraphViewEndpoint, RawGraphViewGroup, RawGraphViewNode, RawGraphViewNote, RawGraphViewPort,
    RawGraphViewVariable, decode_graph_view_asset,
};

/// Import fingerprint salt for the encoder and its payload layout.
pub const GRAPH_VIEW_ENCODER_VERSION: &str = "graph-view-typed-payload-acaciadata";

#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewDescriptorSnapshot {
    pub key: String,
    pub label: String,
    pub color: Option<[f32; 4]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewPortSnapshot {
    pub id: GraphViewPortId,
    pub descriptor: GraphViewDescriptorSnapshot,
    pub data_type: GraphViewDescriptorSnapshot,
    pub direction: GraphViewPortDirection,
    pub capacity: GraphViewPortCapacity,
    pub order: i32,
    pub value_preview: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewNodeSnapshot {
    pub id: GraphViewNodeId,
    pub descriptor: GraphViewDescriptorSnapshot,
    pub category: String,
    pub icon: Option<String>,
    pub summary: Option<String>,
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub parent: Option<GraphViewNodeId>,
    pub ports: Vec<GraphViewPortSnapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphViewEndpointSnapshot {
    pub node: GraphViewNodeId,
    pub port: Option<GraphViewPortId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewEdgeSnapshot {
    pub id: GraphViewEdgeId,
    pub descriptor: GraphViewDescriptorSnapshot,
    pub from: GraphViewEndpointSnapshot,
    pub to: GraphViewEndpointSnapshot,
    pub order: Option<i32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewVariableSnapshot {
    pub id: GraphViewVariableId,
    pub name: String,
    pub data_type: GraphViewDescriptorSnapshot,
    pub scope: GraphViewVariableScope,
    pub order: i32,
    pub value_preview: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewGroupSnapshot {
    pub id: GraphViewGroupId,
    pub title: String,
    pub bounds: [f32; 4],
    pub members: Vec<GraphViewNodeId>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewNoteSnapshot {
    pub id: GraphViewNoteId,
    pub title: Option<String>,
    pub text: String,
    pub position: [f32; 2],
    pub size: [f32; 2],
}

/// Mutable build-side DTO projected from an authored graph document.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewSnapshot {
    pub graph_id: GraphViewGraphId,
    pub domain: GraphViewDescriptorSnapshot,
    pub domain_version: u32,
    pub title: String,
    pub nodes: Vec<GraphViewNodeSnapshot>,
    pub edges: Vec<GraphViewEdgeSnapshot>,
    pub variables: Vec<GraphViewVariableSnapshot>,
    pub groups: Vec<GraphViewGroupSnapshot>,
    pub notes: Vec<GraphViewNoteSnapshot>,
}

#[derive(Debug, thiserror::Error)]
pub enum GraphViewEncodeError {
    #[error("encoded GraphView snapshot is invalid: {0}")]
    InvalidSnapshot(#[from] GraphViewDecodeError),
    #[error("GraphView snapshot cannot be encoded: {0}")]
    Encode(#[from] acacia_binary::BinaryError),
}

/// Encode a canonical GraphView typed payload.
///
/// Nodes and elements are sorted by stable identity (ports and variables use
/// authored order first), so logically identical snapshots produce identical
/// bytes regardless of input vector iteration order. The encoded bytes are
/// decoded once before return, making importer failures deterministic and
/// preventing invalid references or geometry from entering the asset cache.
pub fn encode_graph_view_asset(
    snapshot: &GraphViewSnapshot,
) -> Result<Vec<u8>, GraphViewEncodeError> {
    let payload = payload_from_snapshot(snapshot);
    let bytes = acacia_binary::typed_payload::encode(GraphView::TYPE_NAME, &payload)?;
    decode_graph_view_asset(&bytes)?;
    Ok(bytes)
}

fn payload_from_snapshot(snapshot: &GraphViewSnapshot) -> RawGraphView {
    let mut nodes = snapshot.nodes.iter().collect::<Vec<_>>();
    nodes.sort_by_key(|node| node.id);
    let nodes = nodes
        .into_iter()
        .map(|node| {
            let mut ports = node.ports.iter().collect::<Vec<_>>();
            ports.sort_by_key(|port| (port.order, port.id));
            RawGraphViewNode {
                id: node.id.uuid().into_bytes(),
                descriptor: descriptor_payload(&node.descriptor),
                category: node.category.clone(),
                icon: node.icon.clone(),
                summary: node.summary.clone(),
                position: node.position,
                size: node.size,
                parent: node.parent.map(|parent| parent.uuid().into_bytes()),
                ports: ports
                    .into_iter()
                    .map(|port| RawGraphViewPort {
                        id: port.id.uuid().into_bytes(),
                        descriptor: descriptor_payload(&port.descriptor),
                        data_type: descriptor_payload(&port.data_type),
                        direction: port.direction,
                        capacity: port.capacity,
                        order: port.order,
                        value_preview: port.value_preview.clone(),
                    })
                    .collect(),
            }
        })
        .collect();

    let mut edges = snapshot.edges.iter().collect::<Vec<_>>();
    edges.sort_by_key(|edge| (edge.order.unwrap_or(i32::MAX), edge.id));
    let edges = edges
        .into_iter()
        .map(|edge| RawGraphViewEdge {
            id: edge.id.uuid().into_bytes(),
            descriptor: descriptor_payload(&edge.descriptor),
            from: endpoint_payload(edge.from),
            to: endpoint_payload(edge.to),
            order: edge.order,
        })
        .collect();

    let mut variables = snapshot.variables.iter().collect::<Vec<_>>();
    variables.sort_by_key(|variable| (variable.order, variable.id));
    let variables = variables
        .into_iter()
        .map(|variable| RawGraphViewVariable {
            id: variable.id.uuid().into_bytes(),
            name: variable.name.clone(),
            data_type: descriptor_payload(&variable.data_type),
            scope: variable.scope,
            order: variable.order,
            value_preview: variable.value_preview.clone(),
        })
        .collect();

    let mut groups = snapshot.groups.iter().collect::<Vec<_>>();
    groups.sort_by_key(|group| group.id);
    let groups = groups
        .into_iter()
        .map(|group| {
            let mut members = group.members.clone();
            members.sort_unstable();
            RawGraphViewGroup {
                id: group.id.uuid().into_bytes(),
                title: group.title.clone(),
                bounds: group.bounds,
                members: members
                    .into_iter()
                    .map(|member| member.uuid().into_bytes())
                    .collect(),
            }
        })
        .collect();

    let mut notes = snapshot.notes.iter().collect::<Vec<_>>();
    notes.sort_by_key(|note| note.id);
    let notes = notes
        .into_iter()
        .map(|note| RawGraphViewNote {
            id: note.id.uuid().into_bytes(),
            title: note.title.clone(),
            text: note.text.clone(),
            position: note.position,
            size: note.size,
        })
        .collect();

    RawGraphView {
        graph_id: snapshot.graph_id.uuid().into_bytes(),
        domain: descriptor_payload(&snapshot.domain),
        domain_version: snapshot.domain_version,
        title: snapshot.title.clone(),
        nodes,
        edges,
        variables,
        groups,
        notes,
    }
}

fn descriptor_payload(descriptor: &GraphViewDescriptorSnapshot) -> RawGraphViewDescriptor {
    RawGraphViewDescriptor {
        key: descriptor.key.clone(),
        label: descriptor.label.clone(),
        color: descriptor.color,
    }
}

fn endpoint_payload(endpoint: GraphViewEndpointSnapshot) -> RawGraphViewEndpoint {
    RawGraphViewEndpoint {
        node: endpoint.node.uuid().into_bytes(),
        port: endpoint.port.map(|port| port.uuid().into_bytes()),
    }
}
