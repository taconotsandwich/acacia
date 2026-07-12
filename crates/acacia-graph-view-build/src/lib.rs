//! Build/import-side construction and deterministic encoding for GraphView assets.
//!
//! Runtime targets must depend on `acacia-graph-view`, not this crate. Keeping
//! the mutable snapshot DTOs and encoder here makes the player-side asset
//! decode-only even when graph visualization is enabled.

use acacia_graph_view::{decode_graph_view_asset, GraphViewDecodeError};
pub use acacia_graph_view::{
    GraphViewEdgeId, GraphViewGraphId, GraphViewGroupId, GraphViewNodeId, GraphViewNoteId,
    GraphViewPortCapacity, GraphViewPortDirection, GraphViewPortId, GraphViewVariableId,
    GraphViewVariableScope, GRAPH_VIEW_BINARY_MAGIC, GRAPH_VIEW_BINARY_VERSION,
};
use uuid::Uuid;

/// Import fingerprint salt for the encoder and its binary layout.
pub const GRAPH_VIEW_ENCODER_VERSION: &str = "graph-view-binary-v1";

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
    #[error("GraphView {field} count {actual} does not fit the binary format")]
    TooManyItems { field: &'static str, actual: usize },
    #[error("GraphView {field} string is {actual} bytes and does not fit the binary format")]
    StringTooLong { field: &'static str, actual: usize },
    #[error("encoded GraphView snapshot is invalid: {0}")]
    InvalidSnapshot(#[from] GraphViewDecodeError),
}

/// Encode a canonical GraphView binary.
///
/// Nodes and elements are sorted by stable identity (ports and variables use
/// authored order first), so logically identical snapshots produce identical
/// bytes regardless of input vector iteration order. The encoded bytes are
/// decoded once before return, making importer failures deterministic and
/// preventing invalid references or geometry from entering the asset cache.
pub fn encode_graph_view_asset(
    snapshot: &GraphViewSnapshot,
) -> Result<Vec<u8>, GraphViewEncodeError> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&GRAPH_VIEW_BINARY_MAGIC);
    write_u16(&mut bytes, GRAPH_VIEW_BINARY_VERSION);
    write_u16(&mut bytes, 0);
    write_uuid(&mut bytes, snapshot.graph_id.uuid());
    write_descriptor(&mut bytes, "domain", &snapshot.domain)?;
    write_u32(&mut bytes, snapshot.domain_version);
    write_string(&mut bytes, "title", &snapshot.title)?;

    let mut nodes = snapshot.nodes.iter().collect::<Vec<_>>();
    nodes.sort_by_key(|node| node.id);
    write_count(&mut bytes, "nodes", nodes.len())?;
    for node in nodes {
        write_uuid(&mut bytes, node.id.uuid());
        write_descriptor(&mut bytes, "node", &node.descriptor)?;
        write_string(&mut bytes, "node category", &node.category)?;
        write_optional_string(&mut bytes, "node icon", node.icon.as_deref())?;
        write_optional_string(&mut bytes, "node summary", node.summary.as_deref())?;
        write_vec2(&mut bytes, node.position);
        write_vec2(&mut bytes, node.size);
        write_optional_uuid(&mut bytes, node.parent.map(GraphViewNodeId::uuid));

        let mut ports = node.ports.iter().collect::<Vec<_>>();
        ports.sort_by_key(|port| (port.order, port.id));
        write_count(&mut bytes, "node ports", ports.len())?;
        for port in ports {
            write_uuid(&mut bytes, port.id.uuid());
            write_descriptor(&mut bytes, "port", &port.descriptor)?;
            write_descriptor(&mut bytes, "port data type", &port.data_type)?;
            bytes.push(match port.direction {
                GraphViewPortDirection::Input => 0,
                GraphViewPortDirection::Output => 1,
            });
            bytes.push(match port.capacity {
                GraphViewPortCapacity::None => 0,
                GraphViewPortCapacity::Single => 1,
                GraphViewPortCapacity::Multi => 2,
            });
            write_i32(&mut bytes, port.order);
            write_optional_string(
                &mut bytes,
                "port value preview",
                port.value_preview.as_deref(),
            )?;
        }
    }

    let mut edges = snapshot.edges.iter().collect::<Vec<_>>();
    edges.sort_by_key(|edge| (edge.order.unwrap_or(i32::MAX), edge.id));
    write_count(&mut bytes, "edges", edges.len())?;
    for edge in edges {
        write_uuid(&mut bytes, edge.id.uuid());
        write_descriptor(&mut bytes, "edge", &edge.descriptor)?;
        write_endpoint(&mut bytes, edge.from);
        write_endpoint(&mut bytes, edge.to);
        write_optional_i32(&mut bytes, edge.order);
    }

    let mut variables = snapshot.variables.iter().collect::<Vec<_>>();
    variables.sort_by_key(|variable| (variable.order, variable.id));
    write_count(&mut bytes, "variables", variables.len())?;
    for variable in variables {
        write_uuid(&mut bytes, variable.id.uuid());
        write_string(&mut bytes, "variable name", &variable.name)?;
        write_descriptor(&mut bytes, "variable data type", &variable.data_type)?;
        bytes.push(match variable.scope {
            GraphViewVariableScope::Local => 0,
            GraphViewVariableScope::Input => 1,
            GraphViewVariableScope::Output => 2,
        });
        write_i32(&mut bytes, variable.order);
        write_optional_string(
            &mut bytes,
            "variable value preview",
            variable.value_preview.as_deref(),
        )?;
    }

    let mut groups = snapshot.groups.iter().collect::<Vec<_>>();
    groups.sort_by_key(|group| group.id);
    write_count(&mut bytes, "groups", groups.len())?;
    for group in groups {
        write_uuid(&mut bytes, group.id.uuid());
        write_string(&mut bytes, "group title", &group.title)?;
        write_vec4(&mut bytes, group.bounds);
        let mut members = group.members.clone();
        members.sort_unstable();
        write_count(&mut bytes, "group members", members.len())?;
        for member in members {
            write_uuid(&mut bytes, member.uuid());
        }
    }

    let mut notes = snapshot.notes.iter().collect::<Vec<_>>();
    notes.sort_by_key(|note| note.id);
    write_count(&mut bytes, "notes", notes.len())?;
    for note in notes {
        write_uuid(&mut bytes, note.id.uuid());
        write_optional_string(&mut bytes, "note title", note.title.as_deref())?;
        write_string(&mut bytes, "note text", &note.text)?;
        write_vec2(&mut bytes, note.position);
        write_vec2(&mut bytes, note.size);
    }

    decode_graph_view_asset(&bytes)?;
    Ok(bytes)
}

fn write_descriptor(
    bytes: &mut Vec<u8>,
    field: &'static str,
    descriptor: &GraphViewDescriptorSnapshot,
) -> Result<(), GraphViewEncodeError> {
    write_string(bytes, field, &descriptor.key)?;
    write_string(bytes, field, &descriptor.label)?;
    match descriptor.color {
        None => bytes.push(0),
        Some(color) => {
            bytes.push(1);
            write_vec4(bytes, color);
        }
    }
    Ok(())
}

fn write_endpoint(bytes: &mut Vec<u8>, endpoint: GraphViewEndpointSnapshot) {
    write_uuid(bytes, endpoint.node.uuid());
    write_optional_uuid(bytes, endpoint.port.map(GraphViewPortId::uuid));
}

fn write_count(
    bytes: &mut Vec<u8>,
    field: &'static str,
    count: usize,
) -> Result<(), GraphViewEncodeError> {
    let count = u32::try_from(count).map_err(|_| GraphViewEncodeError::TooManyItems {
        field,
        actual: count,
    })?;
    write_u32(bytes, count);
    Ok(())
}

fn write_string(
    bytes: &mut Vec<u8>,
    field: &'static str,
    value: &str,
) -> Result<(), GraphViewEncodeError> {
    let length = u32::try_from(value.len()).map_err(|_| GraphViewEncodeError::StringTooLong {
        field,
        actual: value.len(),
    })?;
    write_u32(bytes, length);
    bytes.extend_from_slice(value.as_bytes());
    Ok(())
}

fn write_optional_string(
    bytes: &mut Vec<u8>,
    field: &'static str,
    value: Option<&str>,
) -> Result<(), GraphViewEncodeError> {
    match value {
        None => bytes.push(0),
        Some(value) => {
            bytes.push(1);
            write_string(bytes, field, value)?;
        }
    }
    Ok(())
}

fn write_optional_uuid(bytes: &mut Vec<u8>, value: Option<Uuid>) {
    match value {
        None => bytes.push(0),
        Some(value) => {
            bytes.push(1);
            write_uuid(bytes, value);
        }
    }
}

fn write_optional_i32(bytes: &mut Vec<u8>, value: Option<i32>) {
    match value {
        None => bytes.push(0),
        Some(value) => {
            bytes.push(1);
            write_i32(bytes, value);
        }
    }
}

fn write_uuid(bytes: &mut Vec<u8>, value: Uuid) {
    bytes.extend_from_slice(value.as_bytes());
}

fn write_u16(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_i32(bytes: &mut Vec<u8>, value: i32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_f32(bytes: &mut Vec<u8>, value: f32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn write_vec2(bytes: &mut Vec<u8>, value: [f32; 2]) {
    write_f32(bytes, value[0]);
    write_f32(bytes, value[1]);
}

fn write_vec4(bytes: &mut Vec<u8>, value: [f32; 4]) {
    for component in value {
        write_f32(bytes, component);
    }
}
