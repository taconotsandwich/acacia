use std::collections::{HashMap, HashSet};

use crate::document::ModelDocument;

pub(super) fn imported_node_names(doc: &ModelDocument) -> Vec<String> {
    let mut used = HashMap::<Option<usize>, HashSet<String>>::new();
    // Reserve valid source names first, so cleaning an earlier sibling cannot
    // steal a later sibling's authored name. Existing valid names stay intact.
    for node in &doc.nodes {
        if acacia_node::name::validate(&node.name).is_ok() {
            used.entry(node.parent)
                .or_default()
                .insert(node.name.clone());
        }
    }
    doc.nodes
        .iter()
        .map(|node| {
            if acacia_node::name::validate(&node.name).is_ok() {
                return node.name.clone();
            }
            let siblings = used.entry(node.parent).or_default();
            let base = acacia_node::name::from_imported(&node.name);
            let mut candidate = base.clone();
            let mut ordinal = 2;
            while !siblings.insert(candidate.clone()) {
                candidate = acacia_node::name::from_imported(&format!("{ordinal}_{base}"));
                ordinal += 1;
            }
            candidate
        })
        .collect()
}
