//! The authored node each element a compile made up stands for, so what the
//! compile says about those elements reaches a node the author can see.

use std::collections::HashMap;

use acacia_graph::{GraphDiagnostic, GraphDiagnostics, GraphElementId, NodeId};
use xxhash_rust::xxh3::xxh3_128;

struct Origin {
    node: NodeId,
    context: String,
}

#[derive(Default)]
pub(in crate::graph_authoring) struct Origins(HashMap<GraphElementId, Origin>);

impl Origins {
    /// Records that `element` stands for `node`, with `context` leading
    /// whatever the compile says about it.
    pub(super) fn insert(&mut self, element: GraphElementId, node: NodeId, context: &str) {
        self.0.insert(
            element,
            Origin {
                node,
                context: context.to_owned(),
            },
        );
    }

    pub(in crate::graph_authoring) fn contains(&self, element: &GraphElementId) -> bool {
        self.0.contains_key(element)
    }

    pub(in crate::graph_authoring) fn extend(&mut self, other: Origins) {
        self.0.extend(other.0);
    }

    /// `diagnostic`, on the authored node its element stands for when a
    /// compile made that element up.
    pub(in crate::graph_authoring) fn remap(&self, diagnostic: GraphDiagnostic) -> GraphDiagnostic {
        match diagnostic.element.and_then(|element| self.0.get(&element)) {
            Some(origin) => onto(diagnostic, origin.node, &origin.context),
            None => diagnostic,
        }
    }

    /// Every diagnostic remapped, each one once.
    pub(in crate::graph_authoring) fn remap_all(
        &self,
        diagnostics: impl IntoIterator<Item = GraphDiagnostic>,
    ) -> GraphDiagnostics {
        unique(diagnostics.into_iter().map(|diagnostic| self.remap(diagnostic)))
    }
}

/// Every diagnostic about a subgraph's body, on the Subgraph node `node`
/// using it, each one once.
pub(super) fn onto_node(
    diagnostics: impl IntoIterator<Item = GraphDiagnostic>,
    node: NodeId,
    context: &str,
) -> GraphDiagnostics {
    unique(
        diagnostics
            .into_iter()
            .map(|diagnostic| onto(diagnostic, node, context)),
    )
}

/// The id of the element standing for `element` in the copy of a body that
/// `owner` made, in the given `role`.
pub(super) fn derived_id(owner: NodeId, element: GraphElementId, role: u8) -> u128 {
    let mut bytes = [0; 33];
    bytes[..16].copy_from_slice(owner.value().as_bytes());
    bytes[16..32].copy_from_slice(element.value().as_bytes());
    bytes[32] = role;
    xxh3_128(&bytes)
}

fn onto(mut diagnostic: GraphDiagnostic, node: NodeId, context: &str) -> GraphDiagnostic {
    diagnostic.element = Some(GraphElementId::Node(node));
    diagnostic.property = None;
    diagnostic.fixes.clear();
    diagnostic.message = format!("{context}{}", diagnostic.message);
    diagnostic
}

fn unique(diagnostics: impl Iterator<Item = GraphDiagnostic>) -> GraphDiagnostics {
    let mut seen = Vec::new();
    for diagnostic in diagnostics {
        if !seen.contains(&diagnostic) {
            seen.push(diagnostic);
        }
    }
    let mut out = GraphDiagnostics::new();
    for diagnostic in seen {
        out.push(diagnostic);
    }
    out
}
