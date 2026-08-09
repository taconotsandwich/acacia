use serde::{Deserialize, Serialize};

use crate::{GraphViewPortCapacity, GraphViewPortDirection, GraphViewVariableScope};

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
