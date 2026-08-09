use serde::{Deserialize, Serialize};

use crate::{
    GraphViewAsset, GraphViewDescriptor, GraphViewEdge, GraphViewEndpoint, GraphViewGroup,
    GraphViewNode, GraphViewNote, GraphViewPort, GraphViewPortCapacity, GraphViewPortDirection,
    GraphViewVariable, GraphViewVariableScope,
};

pub const GRAPH_VIEW_PAYLOAD_TYPE: &str = "GraphView";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawGraphViewDescriptor {
    pub key: String,
    pub label: String,
    pub color: Option<[f32; 4]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawGraphViewPort {
    pub id: [u8; 16],
    pub descriptor: RawGraphViewDescriptor,
    pub data_type: RawGraphViewDescriptor,
    pub direction: GraphViewPortDirection,
    pub capacity: GraphViewPortCapacity,
    pub order: i32,
    pub value_preview: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawGraphViewNode {
    pub id: [u8; 16],
    pub descriptor: RawGraphViewDescriptor,
    pub category: String,
    pub icon: Option<String>,
    pub summary: Option<String>,
    pub position: [f32; 2],
    pub size: [f32; 2],
    pub parent: Option<[u8; 16]>,
    pub ports: Vec<RawGraphViewPort>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawGraphViewEndpoint {
    pub node: [u8; 16],
    pub port: Option<[u8; 16]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawGraphViewEdge {
    pub id: [u8; 16],
    pub descriptor: RawGraphViewDescriptor,
    pub from: RawGraphViewEndpoint,
    pub to: RawGraphViewEndpoint,
    pub order: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawGraphViewVariable {
    pub id: [u8; 16],
    pub name: String,
    pub data_type: RawGraphViewDescriptor,
    pub scope: GraphViewVariableScope,
    pub order: i32,
    pub value_preview: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawGraphViewGroup {
    pub id: [u8; 16],
    pub title: String,
    pub bounds: [f32; 4],
    pub members: Vec<[u8; 16]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawGraphViewNote {
    pub id: [u8; 16],
    pub title: Option<String>,
    pub text: String,
    pub position: [f32; 2],
    pub size: [f32; 2],
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RawGraphViewAsset {
    pub graph_id: [u8; 16],
    pub domain: RawGraphViewDescriptor,
    pub domain_version: u32,
    pub title: String,
    pub nodes: Vec<RawGraphViewNode>,
    pub edges: Vec<RawGraphViewEdge>,
    pub variables: Vec<RawGraphViewVariable>,
    pub groups: Vec<RawGraphViewGroup>,
    pub notes: Vec<RawGraphViewNote>,
}

impl From<GraphViewDescriptor> for RawGraphViewDescriptor {
    fn from(descriptor: GraphViewDescriptor) -> Self {
        Self {
            key: descriptor.key,
            label: descriptor.label,
            color: descriptor.color,
        }
    }
}

impl From<GraphViewPort> for RawGraphViewPort {
    fn from(port: GraphViewPort) -> Self {
        Self {
            id: port.id.uuid().into_bytes(),
            descriptor: port.descriptor.into(),
            data_type: port.data_type.into(),
            direction: port.direction,
            capacity: port.capacity,
            order: port.order,
            value_preview: port.value_preview,
        }
    }
}

impl From<GraphViewNode> for RawGraphViewNode {
    fn from(node: GraphViewNode) -> Self {
        Self {
            id: node.id.uuid().into_bytes(),
            descriptor: node.descriptor.into(),
            category: node.category,
            icon: node.icon,
            summary: node.summary,
            position: node.position,
            size: node.size,
            parent: node.parent.map(|parent| parent.uuid().into_bytes()),
            ports: node.ports.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<GraphViewEndpoint> for RawGraphViewEndpoint {
    fn from(endpoint: GraphViewEndpoint) -> Self {
        Self {
            node: endpoint.node.uuid().into_bytes(),
            port: endpoint.port.map(|port| port.uuid().into_bytes()),
        }
    }
}

impl From<GraphViewEdge> for RawGraphViewEdge {
    fn from(edge: GraphViewEdge) -> Self {
        Self {
            id: edge.id.uuid().into_bytes(),
            descriptor: edge.descriptor.into(),
            from: edge.from.into(),
            to: edge.to.into(),
            order: edge.order,
        }
    }
}

impl From<GraphViewVariable> for RawGraphViewVariable {
    fn from(variable: GraphViewVariable) -> Self {
        Self {
            id: variable.id.uuid().into_bytes(),
            name: variable.name,
            data_type: variable.data_type.into(),
            scope: variable.scope,
            order: variable.order,
            value_preview: variable.value_preview,
        }
    }
}

impl From<GraphViewGroup> for RawGraphViewGroup {
    fn from(group: GraphViewGroup) -> Self {
        Self {
            id: group.id.uuid().into_bytes(),
            title: group.title,
            bounds: group.bounds,
            members: group
                .members
                .into_iter()
                .map(|member| member.uuid().into_bytes())
                .collect(),
        }
    }
}

impl From<GraphViewNote> for RawGraphViewNote {
    fn from(note: GraphViewNote) -> Self {
        Self {
            id: note.id.uuid().into_bytes(),
            title: note.title,
            text: note.text,
            position: note.position,
            size: note.size,
        }
    }
}

impl From<GraphViewAsset> for RawGraphViewAsset {
    fn from(asset: GraphViewAsset) -> Self {
        Self {
            graph_id: asset.graph_id.uuid().into_bytes(),
            domain: asset.domain.into(),
            domain_version: asset.domain_version,
            title: asset.title,
            nodes: asset.nodes.into_iter().map(Into::into).collect(),
            edges: asset.edges.into_iter().map(Into::into).collect(),
            variables: asset.variables.into_iter().map(Into::into).collect(),
            groups: asset.groups.into_iter().map(Into::into).collect(),
            notes: asset.notes.into_iter().map(Into::into).collect(),
        }
    }
}
