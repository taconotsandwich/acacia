use std::collections::HashSet;

use acacia_core::{Asset, Resource};
use serde::{Deserialize, Serialize};

use crate::{
    GraphViewEdgeId, GraphViewElementId, GraphViewGraphId, GraphViewGroupId, GraphViewNodeId,
    GraphViewNoteId, GraphViewPortId, GraphViewVariableId,
};

/// A display-safe descriptor copied into the baked runtime view.
///
/// Keys preserve stable domain meaning. Labels and colors are presentation
/// hints only and never participate in execution or authoring.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewDescriptor {
    pub(crate) key: String,
    pub(crate) label: String,
    pub(crate) color: Option<[f32; 4]>,
}

impl GraphViewDescriptor {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn color(&self) -> Option<[f32; 4]> {
        self.color
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GraphViewPortDirection {
    Input,
    Output,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GraphViewPortCapacity {
    None,
    Single,
    Multi,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GraphViewVariableScope {
    Local,
    Input,
    Output,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GraphViewEndpoint {
    pub(crate) node: GraphViewNodeId,
    pub(crate) port: Option<GraphViewPortId>,
}

impl GraphViewEndpoint {
    pub const fn node(self) -> GraphViewNodeId {
        self.node
    }

    pub const fn port(self) -> Option<GraphViewPortId> {
        self.port
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewPort {
    pub(crate) id: GraphViewPortId,
    pub(crate) descriptor: GraphViewDescriptor,
    pub(crate) data_type: GraphViewDescriptor,
    pub(crate) direction: GraphViewPortDirection,
    pub(crate) capacity: GraphViewPortCapacity,
    pub(crate) order: i32,
    pub(crate) value_preview: Option<String>,
}

impl GraphViewPort {
    pub const fn id(&self) -> GraphViewPortId {
        self.id
    }

    pub fn descriptor(&self) -> &GraphViewDescriptor {
        &self.descriptor
    }

    pub fn data_type(&self) -> &GraphViewDescriptor {
        &self.data_type
    }

    pub const fn direction(&self) -> GraphViewPortDirection {
        self.direction
    }

    pub const fn capacity(&self) -> GraphViewPortCapacity {
        self.capacity
    }

    pub const fn order(&self) -> i32 {
        self.order
    }

    pub fn value_preview(&self) -> Option<&str> {
        self.value_preview.as_deref()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewNode {
    pub(crate) id: GraphViewNodeId,
    pub(crate) descriptor: GraphViewDescriptor,
    pub(crate) category: String,
    pub(crate) icon: Option<String>,
    pub(crate) summary: Option<String>,
    pub(crate) position: [f32; 2],
    pub(crate) size: [f32; 2],
    pub(crate) parent: Option<GraphViewNodeId>,
    pub(crate) ports: Vec<GraphViewPort>,
}

impl GraphViewNode {
    pub const fn id(&self) -> GraphViewNodeId {
        self.id
    }

    pub fn descriptor(&self) -> &GraphViewDescriptor {
        &self.descriptor
    }

    pub fn category(&self) -> &str {
        &self.category
    }

    pub fn icon(&self) -> Option<&str> {
        self.icon.as_deref()
    }

    pub fn summary(&self) -> Option<&str> {
        self.summary.as_deref()
    }

    pub const fn position(&self) -> [f32; 2] {
        self.position
    }

    pub const fn size(&self) -> [f32; 2] {
        self.size
    }

    pub const fn parent(&self) -> Option<GraphViewNodeId> {
        self.parent
    }

    pub fn ports(&self) -> &[GraphViewPort] {
        &self.ports
    }

    pub fn port(&self, id: GraphViewPortId) -> Option<&GraphViewPort> {
        self.ports.iter().find(|port| port.id == id)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewEdge {
    pub(crate) id: GraphViewEdgeId,
    pub(crate) descriptor: GraphViewDescriptor,
    pub(crate) from: GraphViewEndpoint,
    pub(crate) to: GraphViewEndpoint,
    pub(crate) order: Option<i32>,
}

impl GraphViewEdge {
    pub const fn id(&self) -> GraphViewEdgeId {
        self.id
    }

    pub fn descriptor(&self) -> &GraphViewDescriptor {
        &self.descriptor
    }

    pub const fn from(&self) -> GraphViewEndpoint {
        self.from
    }

    pub const fn to(&self) -> GraphViewEndpoint {
        self.to
    }

    pub const fn order(&self) -> Option<i32> {
        self.order
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewVariable {
    pub(crate) id: GraphViewVariableId,
    pub(crate) name: String,
    pub(crate) data_type: GraphViewDescriptor,
    pub(crate) scope: GraphViewVariableScope,
    pub(crate) order: i32,
    pub(crate) value_preview: Option<String>,
}

impl GraphViewVariable {
    pub const fn id(&self) -> GraphViewVariableId {
        self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn data_type(&self) -> &GraphViewDescriptor {
        &self.data_type
    }

    pub const fn scope(&self) -> GraphViewVariableScope {
        self.scope
    }

    pub const fn order(&self) -> i32 {
        self.order
    }

    pub fn value_preview(&self) -> Option<&str> {
        self.value_preview.as_deref()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewGroup {
    pub(crate) id: GraphViewGroupId,
    pub(crate) title: String,
    pub(crate) bounds: [f32; 4],
    pub(crate) members: Vec<GraphViewNodeId>,
}

impl GraphViewGroup {
    pub const fn id(&self) -> GraphViewGroupId {
        self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub const fn bounds(&self) -> [f32; 4] {
        self.bounds
    }

    pub fn members(&self) -> &[GraphViewNodeId] {
        &self.members
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphViewNote {
    pub(crate) id: GraphViewNoteId,
    pub(crate) title: Option<String>,
    pub(crate) text: String,
    pub(crate) position: [f32; 2],
    pub(crate) size: [f32; 2],
}

impl GraphViewNote {
    pub const fn id(&self) -> GraphViewNoteId {
        self.id
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    pub const fn position(&self) -> [f32; 2] {
        self.position
    }

    pub const fn size(&self) -> [f32; 2] {
        self.size
    }
}

#[derive(Debug, Clone, Copy)]
pub enum GraphViewElementRef<'a> {
    Node(&'a GraphViewNode),
    Port {
        node: &'a GraphViewNode,
        port: &'a GraphViewPort,
    },
    Edge(&'a GraphViewEdge),
    Variable(&'a GraphViewVariable),
    Group(&'a GraphViewGroup),
    Note(&'a GraphViewNote),
}

impl GraphViewElementRef<'_> {
    pub const fn id(self) -> GraphViewElementId {
        match self {
            Self::Node(node) => GraphViewElementId::Node(node.id),
            Self::Port { port, .. } => GraphViewElementId::Port(port.id),
            Self::Edge(edge) => GraphViewElementId::Edge(edge.id),
            Self::Variable(variable) => GraphViewElementId::Variable(variable.id),
            Self::Group(group) => GraphViewElementId::Group(group.id),
            Self::Note(note) => GraphViewElementId::Note(note.id),
        }
    }
}

/// Decode-only graph presentation asset used by players and play mode.
///
/// All topology fields are private and exposed only through shared references.
/// The sole construction path is the validated payload loader; authoring and
/// encoding live in the build-only `acacia-graph-view-build` crate.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    try_from = "crate::payload::RawGraphViewAsset",
    into = "crate::payload::RawGraphViewAsset"
)]
pub struct GraphViewAsset {
    pub(crate) graph_id: GraphViewGraphId,
    pub(crate) domain: GraphViewDescriptor,
    pub(crate) domain_version: u32,
    pub(crate) title: String,
    pub(crate) nodes: Vec<GraphViewNode>,
    pub(crate) edges: Vec<GraphViewEdge>,
    pub(crate) variables: Vec<GraphViewVariable>,
    pub(crate) groups: Vec<GraphViewGroup>,
    pub(crate) notes: Vec<GraphViewNote>,
    pub(crate) element_ids: HashSet<GraphViewElementId>,
}

impl Resource for GraphViewAsset {}
impl Asset for GraphViewAsset {}

impl GraphViewAsset {
    pub const fn graph_id(&self) -> GraphViewGraphId {
        self.graph_id
    }

    pub fn domain(&self) -> &GraphViewDescriptor {
        &self.domain
    }

    pub const fn domain_version(&self) -> u32 {
        self.domain_version
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn nodes(&self) -> &[GraphViewNode] {
        &self.nodes
    }

    pub fn edges(&self) -> &[GraphViewEdge] {
        &self.edges
    }

    pub fn variables(&self) -> &[GraphViewVariable] {
        &self.variables
    }

    pub fn groups(&self) -> &[GraphViewGroup] {
        &self.groups
    }

    pub fn notes(&self) -> &[GraphViewNote] {
        &self.notes
    }

    pub fn node(&self, id: GraphViewNodeId) -> Option<&GraphViewNode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    pub fn port(&self, id: GraphViewPortId) -> Option<(&GraphViewNode, &GraphViewPort)> {
        self.nodes
            .iter()
            .find_map(|node| node.port(id).map(|port| (node, port)))
    }

    pub fn edge(&self, id: GraphViewEdgeId) -> Option<&GraphViewEdge> {
        self.edges.iter().find(|edge| edge.id == id)
    }

    pub fn variable(&self, id: GraphViewVariableId) -> Option<&GraphViewVariable> {
        self.variables.iter().find(|variable| variable.id == id)
    }

    pub fn group(&self, id: GraphViewGroupId) -> Option<&GraphViewGroup> {
        self.groups.iter().find(|group| group.id == id)
    }

    pub fn note(&self, id: GraphViewNoteId) -> Option<&GraphViewNote> {
        self.notes.iter().find(|note| note.id == id)
    }

    pub fn contains(&self, id: GraphViewElementId) -> bool {
        self.element_ids.contains(&id)
    }

    pub fn element(&self, id: GraphViewElementId) -> Option<GraphViewElementRef<'_>> {
        match id {
            GraphViewElementId::Node(id) => self.node(id).map(GraphViewElementRef::Node),
            GraphViewElementId::Port(id) => self
                .port(id)
                .map(|(node, port)| GraphViewElementRef::Port { node, port }),
            GraphViewElementId::Edge(id) => self.edge(id).map(GraphViewElementRef::Edge),
            GraphViewElementId::Variable(id) => {
                self.variable(id).map(GraphViewElementRef::Variable)
            }
            GraphViewElementId::Group(id) => self.group(id).map(GraphViewElementRef::Group),
            GraphViewElementId::Note(id) => self.note(id).map(GraphViewElementRef::Note),
        }
    }

    pub fn elements(&self) -> impl Iterator<Item = GraphViewElementRef<'_>> {
        let nodes = self.nodes.iter().flat_map(|node| {
            std::iter::once(GraphViewElementRef::Node(node)).chain(
                node.ports
                    .iter()
                    .map(|port| GraphViewElementRef::Port { node, port }),
            )
        });
        nodes
            .chain(self.edges.iter().map(GraphViewElementRef::Edge))
            .chain(self.variables.iter().map(GraphViewElementRef::Variable))
            .chain(self.groups.iter().map(GraphViewElementRef::Group))
            .chain(self.notes.iter().map(GraphViewElementRef::Note))
    }

    /// Union of node, group, and note geometry as `[x, y, width, height]`.
    pub fn bounds(&self) -> Option<[f32; 4]> {
        let mut bounds = None;
        for node in &self.nodes {
            include_rect(
                &mut bounds,
                [
                    node.position[0],
                    node.position[1],
                    node.size[0],
                    node.size[1],
                ],
            );
        }
        for group in &self.groups {
            include_rect(&mut bounds, group.bounds);
        }
        for note in &self.notes {
            include_rect(
                &mut bounds,
                [
                    note.position[0],
                    note.position[1],
                    note.size[0],
                    note.size[1],
                ],
            );
        }
        bounds
    }
}

fn include_rect(bounds: &mut Option<[f32; 4]>, rect: [f32; 4]) {
    match bounds {
        None => *bounds = Some(rect),
        Some(current) => {
            let min_x = current[0].min(rect[0]);
            let min_y = current[1].min(rect[1]);
            let max_x = (current[0] + current[2]).max(rect[0] + rect[2]);
            let max_y = (current[1] + current[3]).max(rect[1] + rect[3]);
            *current = [min_x, min_y, max_x - min_x, max_y - min_y];
        }
    }
}
