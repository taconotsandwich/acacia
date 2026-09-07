use super::{MountedUiInstance, UiCollectionRecord, UiSelectionKey};

/// Flatten the expanded hierarchy into the order the existing recycler reads.
pub(crate) fn order(
    records: &[UiCollectionRecord],
    expanded: &[UiSelectionKey],
) -> Vec<(usize, u32)> {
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

impl MountedUiInstance {
    pub(crate) fn tree_view_index(&self, element: u32) -> Option<usize> {
        if self.view().node(element).tag != "tree-view" {
            return None;
        }
        self.document
            .collection_views
            .iter()
            .position(|view| view.element == element)
    }

    pub(crate) fn tree_item(&self, node: u32) -> Option<(usize, usize)> {
        let (view, item) = self.projected_item(node)?;
        self.tree_view_index(self.document.collection_views[view].element)?;
        Some((view, item))
    }
}
