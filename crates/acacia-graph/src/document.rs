use std::collections::HashSet;

use acacia_api_desc::DescriptorRef;
use serde::{Deserialize, Serialize};

use crate::{
    EdgeId, GraphId, GraphValue, GroupId, NodeId, NoteId, OpaqueTable, PortId, PropertyMap,
    VariableId,
};

pub const GRAPH_FORMAT_VERSION: u32 = 1;
pub const GRAPH_SCHEMA: &str = "acacia.graph.v1";
pub const GRAPH_SOURCE_TYPE: &str = "Graph";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphDocument {
    pub format_version: u32,
    pub id: GraphId,
    #[serde(with = "crate::descriptor::descriptor_ref_serde")]
    pub domain: DescriptorRef,
    pub domain_version: u32,
    #[serde(default)]
    pub settings: PropertyMap,
    #[serde(default)]
    pub nodes: Vec<GraphNode>,
    #[serde(default)]
    pub edges: Vec<GraphEdge>,
    #[serde(default)]
    pub variables: Vec<GraphVariable>,
    #[serde(default)]
    pub groups: Vec<GraphGroup>,
    #[serde(default)]
    pub notes: Vec<GraphNote>,
    #[serde(default)]
    pub extensions: OpaqueTable,
}

impl GraphDocument {
    pub fn new(id: GraphId, domain: DescriptorRef, domain_version: u32) -> Self {
        Self {
            format_version: GRAPH_FORMAT_VERSION,
            id,
            domain,
            domain_version,
            settings: PropertyMap::new(),
            nodes: Vec::new(),
            edges: Vec::new(),
            variables: Vec::new(),
            groups: Vec::new(),
            notes: Vec::new(),
            extensions: OpaqueTable::new(),
        }
    }

    pub fn node(&self, id: NodeId) -> Option<&GraphNode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    pub fn port(&self, id: PortId) -> Option<(&GraphNode, &GraphPort)> {
        self.nodes.iter().find_map(|node| {
            node.ports
                .iter()
                .find(|port| port.id == id)
                .map(|port| (node, port))
        })
    }

    /// The nodes directly inside `parent`, or at the top level for `None`, in
    /// authored order: by `order`, those without one last, then by id.
    pub fn children(&self, parent: Option<NodeId>) -> Vec<&GraphNode> {
        let mut children = self
            .nodes
            .iter()
            .filter(|node| node.parent == parent)
            .collect::<Vec<_>>();
        children.sort_by_key(|node| (node.order.unwrap_or(i32::MAX), node.id));
        children
    }

    /// `node` and every node inside it, at any depth.
    pub fn subtree(&self, node: NodeId) -> HashSet<NodeId> {
        let mut subtree = HashSet::from([node]);
        let mut pending = vec![node];
        while let Some(parent) = pending.pop() {
            for child in &self.nodes {
                if child.parent == Some(parent) && subtree.insert(child.id) {
                    pending.push(child.id);
                }
            }
        }
        subtree
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphNode {
    pub id: NodeId,
    #[serde(with = "crate::descriptor::descriptor_ref_serde")]
    pub kind: DescriptorRef,
    pub kind_version: u32,
    pub position: [f32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub authored_size: Option<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<NodeId>,
    /// Where the node stands among its parent's children, when the parent's
    /// kind declares them ordered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<i32>,
    #[serde(default)]
    pub properties: PropertyMap,
    #[serde(default)]
    pub ports: Vec<GraphPort>,
    #[serde(default)]
    pub extensions: OpaqueTable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphPort {
    pub id: PortId,
    #[serde(with = "crate::descriptor::descriptor_ref_serde")]
    pub definition: DescriptorRef,
    pub direction: PortDirection,
    #[serde(with = "crate::descriptor::descriptor_ref_serde")]
    pub data_type: DescriptorRef,
    pub capacity: PortCapacity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<GraphValue>,
    pub order: i32,
    #[serde(default)]
    pub extensions: OpaqueTable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortDirection {
    Input,
    Output,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortCapacity {
    None,
    Single,
    Multi,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphEdge {
    pub id: EdgeId,
    #[serde(with = "crate::descriptor::descriptor_ref_serde")]
    pub kind: DescriptorRef,
    pub from: GraphEndpoint,
    pub to: GraphEndpoint,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<i32>,
    #[serde(default)]
    pub properties: PropertyMap,
    #[serde(default)]
    pub extensions: OpaqueTable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphEndpoint {
    pub node: NodeId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<PortId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphVariable {
    pub id: VariableId,
    pub name: String,
    #[serde(with = "crate::descriptor::descriptor_ref_serde")]
    pub data_type: DescriptorRef,
    pub scope: VariableScope,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<GraphValue>,
    pub order: i32,
    #[serde(default)]
    pub extensions: OpaqueTable,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VariableScope {
    Local,
    Input,
    Output,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphGroup {
    pub id: GroupId,
    pub title: String,
    pub bounds: [f32; 4],
    #[serde(default)]
    pub members: Vec<NodeId>,
    #[serde(default)]
    pub extensions: OpaqueTable,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphNote {
    pub id: NoteId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub text: String,
    pub position: [f32; 2],
    pub size: [f32; 2],
    #[serde(default)]
    pub extensions: OpaqueTable,
}
