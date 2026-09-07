use super::UiSemanticNode;
use crate::MountedUiInstance;

/// A flattened visual row still belongs to its visible logical parent for AT.
pub(super) fn parents(state: &MountedUiInstance, nodes: &mut [UiSemanticNode]) {
    for index in 0..nodes.len() {
        let Some((view, item)) = state.tree_item(nodes[index].node) else {
            continue;
        };
        let projection = state.collections.projection(view).expect("projected tree");
        let root = projection.items[item].root;
        if nodes[index].node != root {
            continue;
        }
        let Some(key) = state.nodes[root as usize].item_key.as_ref() else {
            continue;
        };
        let collection = state.document.collection_views[view].collection;
        let Some(parent_key) = state
            .collection_records(collection)
            .unwrap_or_default()
            .iter()
            .find(|record| &record.key == key)
            .and_then(|record| record.parent.as_ref())
        else {
            continue;
        };
        let Some(parent_item) = projection.item_of(parent_key) else {
            continue;
        };
        let parent = state.identify(projection.items[parent_item].root);
        let Some(parent_index) = nodes.iter().position(|node| node.id == parent) else {
            continue;
        };
        let id = nodes[index].id;
        if let Some(previous) = nodes[index].parent {
            if let Some(previous) = nodes.iter_mut().find(|node| node.id == previous) {
                previous.children.retain(|child| *child != id);
            }
        }
        nodes[parent_index].children.push(id);
        nodes[index].parent = Some(parent);
    }
}
