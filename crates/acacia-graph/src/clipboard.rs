use std::collections::HashSet;

use acacia_api_desc::DescriptorRef;
use serde::{Deserialize, Serialize};

use crate::{
    GraphDocument, GraphEdge, GraphElementId, GraphGroup, GraphNode, GraphNote, GraphVariable,
    OpaqueTable,
};

pub const GRAPH_CLIPBOARD_MIME: &str = "application/x-acacia-graph+toml";
pub const GRAPH_CLIPBOARD_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphFragment {
    pub format_version: u32,
    #[serde(with = "crate::descriptor::descriptor_ref_serde")]
    pub domain: DescriptorRef,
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

impl GraphFragment {
    pub fn new(domain: DescriptorRef) -> Self {
        Self {
            format_version: GRAPH_CLIPBOARD_VERSION,
            domain,
            nodes: Vec::new(),
            edges: Vec::new(),
            variables: Vec::new(),
            groups: Vec::new(),
            notes: Vec::new(),
            extensions: OpaqueTable::new(),
        }
    }

    /// Capture the elements a selection names within `document` into a fragment.
    ///
    /// Nodes, variables, groups, and notes are captured whenever their id is in
    /// the selection, and a node brings every node inside it. An edge is captured
    /// only when BOTH of its endpoints resolve
    /// to selected nodes; a wire that would dangle to an unselected node is
    /// dropped so the fragment stays internally consistent (every edge endpoint
    /// has a node to land on when it is later pasted). Ports are never selected
    /// on their own -- they travel embedded in their owning node -- so a `Port`
    /// or `Edge` named directly in the selection contributes nothing here.
    /// Document order is preserved so the result is deterministic. The fragment
    /// inherits the document's domain, keeping this domain-agnostic: it makes no
    /// assumptions about node kinds or port semantics.
    pub fn from_selection(
        document: &GraphDocument,
        selection: impl IntoIterator<Item = GraphElementId>,
    ) -> Self {
        let mut nodes = HashSet::new();
        let mut variables = HashSet::new();
        let mut groups = HashSet::new();
        let mut notes = HashSet::new();
        for element in selection {
            match element {
                GraphElementId::Node(id) => {
                    nodes.extend(document.subtree(id));
                }
                GraphElementId::Variable(id) => {
                    variables.insert(id);
                }
                GraphElementId::Group(id) => {
                    groups.insert(id);
                }
                GraphElementId::Note(id) => {
                    notes.insert(id);
                }
                GraphElementId::Port(_) | GraphElementId::Edge(_) => {}
            }
        }

        let mut fragment = Self::new(document.domain.clone());
        fragment.nodes = document
            .nodes
            .iter()
            .filter(|node| nodes.contains(&node.id))
            .cloned()
            .collect();
        fragment.edges = document
            .edges
            .iter()
            .filter(|edge| nodes.contains(&edge.from.node) && nodes.contains(&edge.to.node))
            .cloned()
            .collect();
        fragment.variables = document
            .variables
            .iter()
            .filter(|variable| variables.contains(&variable.id))
            .cloned()
            .collect();
        fragment.groups = document
            .groups
            .iter()
            .filter(|group| groups.contains(&group.id))
            .cloned()
            .collect();
        fragment.notes = document
            .notes
            .iter()
            .filter(|note| notes.contains(&note.id))
            .cloned()
            .collect();
        fragment
    }

    pub fn to_toml(&self) -> Result<String, GraphClipboardError> {
        Ok(toml::to_string_pretty(self)?)
    }

    pub fn from_toml(source: &str) -> Result<Self, GraphClipboardError> {
        let fragment: Self = toml::from_str(source)?;
        if fragment.format_version != GRAPH_CLIPBOARD_VERSION {
            return Err(GraphClipboardError::UnsupportedVersion {
                actual: fragment.format_version,
            });
        }
        Ok(fragment)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum GraphClipboardError {
    #[error("failed to decode Graph clipboard TOML: {0}")]
    Decode(#[from] toml::de::Error),
    #[error("failed to encode Graph clipboard TOML: {0}")]
    Encode(#[from] toml::ser::Error),
    #[error("Graph clipboard: unsupported version {actual}; expected {GRAPH_CLIPBOARD_VERSION}")]
    UnsupportedVersion { actual: u32 },
}
