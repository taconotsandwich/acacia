use std::collections::BTreeMap;

use bitflags::bitflags;
use serde::{Deserialize, Serialize};

use crate::{
    GraphDocument, GraphEdge, GraphElementId, GraphGroup, GraphNode, GraphNote, GraphPort, GraphVariable, TransactionId,
};

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct GraphChangeHints: u32 {
        const TOPOLOGY = 1 << 0;
        const GEOMETRY = 1 << 1;
        const VALUE = 1 << 2;
        const SCHEMA = 1 << 3;
        const PRESENTATION = 1 << 4;
        const DIAGNOSTICS = 1 << 5;
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphElementChange {
    pub element: GraphElementId,
    pub hints: GraphChangeHints,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphChangeSet {
    pub transaction: TransactionId,
    pub revision_before: u64,
    pub revision_after: u64,
    pub added: Vec<GraphElementId>,
    pub removed: Vec<GraphElementId>,
    pub updated: Vec<GraphElementChange>,
    pub hints: GraphChangeHints,
}

impl GraphChangeSet {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.updated.is_empty()
    }

    pub(crate) fn between(
        transaction: TransactionId,
        revision_before: u64,
        revision_after: u64,
        before: &GraphDocument,
        after: &GraphDocument,
    ) -> Self {
        let before_elements = elements(before);
        let after_elements = elements(after);
        let mut added = Vec::new();
        let mut removed = Vec::new();
        let mut updated = Vec::new();
        let mut hints = GraphChangeHints::empty();

        for (id, element) in &after_elements {
            match before_elements.get(id) {
                None => {
                    added.push(*id);
                    hints |= added_removed_hints(element);
                }
                Some(previous) => {
                    let element_hints = changed_hints(previous, element);
                    if !element_hints.is_empty() {
                        updated.push(GraphElementChange {
                            element: *id,
                            hints: element_hints,
                        });
                        hints |= element_hints;
                    }
                }
            }
        }
        for (id, element) in &before_elements {
            if !after_elements.contains_key(id) {
                removed.push(*id);
                hints |= added_removed_hints(element);
            }
        }

        if !hints.is_empty() {
            hints |= GraphChangeHints::DIAGNOSTICS;
        }
        added.sort_unstable();
        removed.sort_unstable();
        updated.sort_by_key(|change| change.element);
        Self {
            transaction,
            revision_before,
            revision_after,
            added,
            removed,
            updated,
            hints,
        }
    }
}

#[derive(Clone, Copy)]
enum Element<'a> {
    Node(&'a GraphNode),
    Port(&'a GraphPort),
    Edge(&'a GraphEdge),
    Variable(&'a GraphVariable),
    Group(&'a GraphGroup),
    Note(&'a GraphNote),
}

fn elements(graph: &GraphDocument) -> BTreeMap<GraphElementId, Element<'_>> {
    let mut elements = BTreeMap::new();
    for node in &graph.nodes {
        elements.insert(GraphElementId::Node(node.id), Element::Node(node));
        for port in &node.ports {
            elements.insert(GraphElementId::Port(port.id), Element::Port(port));
        }
    }
    for edge in &graph.edges {
        elements.insert(GraphElementId::Edge(edge.id), Element::Edge(edge));
    }
    for variable in &graph.variables {
        elements.insert(GraphElementId::Variable(variable.id), Element::Variable(variable));
    }
    for group in &graph.groups {
        elements.insert(GraphElementId::Group(group.id), Element::Group(group));
    }
    for note in &graph.notes {
        elements.insert(GraphElementId::Note(note.id), Element::Note(note));
    }
    elements
}

fn hints(parts: &[GraphChangeHints]) -> GraphChangeHints {
    parts.iter().copied().collect()
}

fn added_removed_hints(element: &Element<'_>) -> GraphChangeHints {
    match element {
        Element::Node(_) => hints(&[
            GraphChangeHints::TOPOLOGY,
            GraphChangeHints::GEOMETRY,
            GraphChangeHints::VALUE,
            GraphChangeHints::SCHEMA,
            GraphChangeHints::PRESENTATION,
        ]),
        Element::Port(_) | Element::Edge(_) => hints(&[
            GraphChangeHints::TOPOLOGY,
            GraphChangeHints::VALUE,
            GraphChangeHints::SCHEMA,
        ]),
        Element::Variable(_) => hints(&[
            GraphChangeHints::TOPOLOGY,
            GraphChangeHints::VALUE,
            GraphChangeHints::SCHEMA,
            GraphChangeHints::PRESENTATION,
        ]),
        Element::Group(_) => hints(&[
            GraphChangeHints::TOPOLOGY,
            GraphChangeHints::GEOMETRY,
            GraphChangeHints::PRESENTATION,
        ]),
        Element::Note(_) => hints(&[
            GraphChangeHints::GEOMETRY,
            GraphChangeHints::VALUE,
            GraphChangeHints::PRESENTATION,
        ]),
    }
}

fn changed_hints(before: &Element<'_>, after: &Element<'_>) -> GraphChangeHints {
    match (before, after) {
        (Element::Node(before), Element::Node(after)) => node_hints(before, after),
        (Element::Port(before), Element::Port(after)) => port_hints(before, after),
        (Element::Edge(before), Element::Edge(after)) => edge_hints(before, after),
        (Element::Variable(before), Element::Variable(after)) => variable_hints(before, after),
        (Element::Group(before), Element::Group(after)) => group_hints(before, after),
        (Element::Note(before), Element::Note(after)) => note_hints(before, after),
        _ => GraphChangeHints::TOPOLOGY | GraphChangeHints::SCHEMA,
    }
}

fn node_hints(before: &GraphNode, after: &GraphNode) -> GraphChangeHints {
    let mut hints = GraphChangeHints::empty();
    if before.position != after.position || before.authored_size != after.authored_size {
        hints |= GraphChangeHints::GEOMETRY;
    }
    if before.parent != after.parent || before.order != after.order {
        hints |= GraphChangeHints::TOPOLOGY;
    }
    if before.properties != after.properties {
        hints |= GraphChangeHints::VALUE;
    }
    if before.kind != after.kind || before.kind_version != after.kind_version || before.extensions != after.extensions {
        hints |= GraphChangeHints::SCHEMA;
    }
    hints
}

fn port_hints(before: &GraphPort, after: &GraphPort) -> GraphChangeHints {
    let mut hints = GraphChangeHints::empty();
    if before.default_value != after.default_value {
        hints |= GraphChangeHints::VALUE;
    }
    if before.definition != after.definition
        || before.direction != after.direction
        || before.data_type != after.data_type
        || before.capacity != after.capacity
        || before.order != after.order
        || before.extensions != after.extensions
    {
        hints |= GraphChangeHints::TOPOLOGY | GraphChangeHints::SCHEMA;
    }
    hints
}

fn edge_hints(before: &GraphEdge, after: &GraphEdge) -> GraphChangeHints {
    let mut hints = GraphChangeHints::empty();
    if before.from != after.from || before.to != after.to || before.order != after.order {
        hints |= GraphChangeHints::TOPOLOGY;
    }
    if before.properties != after.properties {
        hints |= GraphChangeHints::VALUE;
    }
    if before.kind != after.kind || before.extensions != after.extensions {
        hints |= GraphChangeHints::SCHEMA;
    }
    hints
}

fn variable_hints(before: &GraphVariable, after: &GraphVariable) -> GraphChangeHints {
    let mut hints = GraphChangeHints::empty();
    if before.default_value != after.default_value {
        hints |= GraphChangeHints::VALUE;
    }
    if before.data_type != after.data_type || before.scope != after.scope || before.extensions != after.extensions {
        hints |= GraphChangeHints::SCHEMA;
    }
    if before.name != after.name || before.order != after.order {
        hints |= GraphChangeHints::PRESENTATION;
    }
    hints
}

fn group_hints(before: &GraphGroup, after: &GraphGroup) -> GraphChangeHints {
    let mut hints = GraphChangeHints::empty();
    if before.bounds != after.bounds {
        hints |= GraphChangeHints::GEOMETRY;
    }
    if before.members != after.members {
        hints |= GraphChangeHints::TOPOLOGY | GraphChangeHints::PRESENTATION;
    }
    if before.title != after.title {
        hints |= GraphChangeHints::PRESENTATION;
    }
    if before.extensions != after.extensions {
        hints |= GraphChangeHints::SCHEMA;
    }
    hints
}

fn note_hints(before: &GraphNote, after: &GraphNote) -> GraphChangeHints {
    let mut hints = GraphChangeHints::empty();
    if before.position != after.position || before.size != after.size {
        hints |= GraphChangeHints::GEOMETRY;
    }
    if before.title != after.title || before.text != after.text {
        hints |= GraphChangeHints::VALUE | GraphChangeHints::PRESENTATION;
    }
    if before.extensions != after.extensions {
        hints |= GraphChangeHints::SCHEMA;
    }
    hints
}

#[cfg(test)]
#[path = "tests/change/mod.rs"]
mod tests;
