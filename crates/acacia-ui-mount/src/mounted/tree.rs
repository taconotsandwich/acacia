use acacia_core::Entity;
use acacia_ecs::World;

use super::{MountedUIInstance, UICollectionRecord, UISelectionKey};
use crate::components::UIElement;

/// Flatten the expanded hierarchy into projected row order.
pub fn order(records: &[UICollectionRecord], expanded: &[UISelectionKey]) -> Vec<(usize, u32)> {
    let mut stack: Vec<_> = records
        .iter()
        .enumerate()
        .rev()
        .filter(|(_, record)| record.parent.is_none())
        .map(|(index, _)| (index, 0))
        .collect();
    let mut rows = Vec::new();
    while let Some((index, depth)) = stack.pop() {
        rows.push((index, depth));
        let key = &records[index].key;
        if expanded.contains(key) {
            stack.extend(
                records
                    .iter()
                    .enumerate()
                    .rev()
                    .filter(|(_, record)| record.parent.as_ref() == Some(key))
                    .map(|(child, _)| (child, depth + 1)),
            );
        }
    }
    rows
}

impl MountedUIInstance {
    pub(crate) fn tree_view_index(&self, world: &World, element: Entity) -> Option<usize> {
        if world
            .get::<UIElement>(element)
            .is_none_or(|el| el.tag != "acacia-tree-view")
        {
            return None;
        }
        self.collection_views.iter().position(|view| view.element == element)
    }

    pub fn tree_item(&self, world: &World, node: Entity) -> Option<(usize, usize)> {
        let (view, item) = self.projected_item(node)?;
        self.tree_view_index(world, self.collection_views[view].element)?;
        Some((view, item))
    }
}
