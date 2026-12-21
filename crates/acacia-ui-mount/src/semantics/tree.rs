use acacia_ecs::World;

use super::UISemanticNode;
use crate::MountedUIInstance;
use crate::ecs_dom::UITreeView;

/// A flattened visual row still belongs to its visible logical parent for AT.
pub fn parents(world: &World, view_dom: UITreeView<'_, '_>, state: &MountedUIInstance, nodes: &mut [UISemanticNode]) {
    for index in 0..nodes.len() {
        let Some((view, item)) = state.tree_item(world, nodes[index].node) else {
            continue;
        };
        let projection = state.collections.projection(view).expect("projected tree");
        let root = projection.mounted[item].1.root;
        if nodes[index].node != root {
            continue;
        }
        let Some(key) = view_dom.item_key(root) else {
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
