use super::UISemanticNode;
use crate::MountedUIInstance;

/// A flattened visual row still belongs to its visible logical parent for AT.
pub fn parents(state: &MountedUIInstance, nodes: &mut [UISemanticNode]) {
    for index in 0..nodes.len() {
        let Some((view, item)) = state.tree_item(nodes[index].node) else {
            continue;
        };
        let projection = state.collections.projection(view).expect("projected tree");
        let root = projection.mounted[item].1.root;
        if nodes[index].node != root {
            continue;
        }
        let view_dom = state.view();
        let Some(live_root) = view_dom.live_node(root) else {
            continue;
        };
        let Some(key) = live_root.state().item_key.as_ref() else {
            continue;
        };
        let collection = state.collection_views[view].collection;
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
        let parent = state.identify(projection.mounted[parent_item].1.root);
        let Some(parent_index) = nodes.iter().position(|node| node.id == parent) else {
            continue;
        };
        let id = nodes[index].id;
        if let Some(previous) = nodes[index].parent
            && let Some(previous) = nodes.iter_mut().find(|node| node.id == previous)
        {
            previous.children.retain(|child| *child != id);
        }
        nodes[parent_index].children.push(id);
        nodes[index].parent = Some(parent);
    }
}
