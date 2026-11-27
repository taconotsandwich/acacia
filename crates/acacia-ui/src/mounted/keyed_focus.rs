use super::{MountedUiInstance, UiCollectionRecord, UiSelectionKey};
use acacia_ui_api::UiCommandError;

pub(crate) struct PendingFocus {
    pub(crate) previous: Option<crate::UiActionSource>,
    pub(crate) next: Option<crate::UiActionSource>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CollectionFocus {
    pub(crate) view: usize,
    pub(crate) key: UiSelectionKey,
    pub(crate) local: u32,
}

impl MountedUiInstance {
    pub(super) fn record_collection_focus(&mut self, previous: Option<crate::UiActionSource>) {
        let next = self
            .focused_node
            .map(|node| crate::UiActionSource::new(self, node));
        if previous.as_ref().map(|source| source.element)
            == next.as_ref().map(|source| source.element)
        {
            return;
        }
        if let Some(pending) = &mut self.pending_focus {
            pending.next = next;
        } else {
            self.pending_focus = Some(PendingFocus { previous, next });
        }
    }

    pub(crate) fn collection_focus_at(&self, node: u32) -> Option<CollectionFocus> {
        let (view, item) = self.projected_item(node)?;
        self.collection_views[view].layout?;
        let projection = self.collections.projection(view)?;
        let root = projection.items[item].root;
        Some(CollectionFocus {
            view,
            key: self.nodes[root as usize].item_key.clone()?,
            local: node - root,
        })
    }

    pub(crate) fn remember_collection_focus(&mut self) {
        if self.logical_focus.is_none() {
            self.logical_focus = self
                .focused_node
                .and_then(|node| self.collection_focus_at(node));
        }
    }

    pub(crate) fn remap_removed_focus(
        &mut self,
        collection: acacia_ui_api::UiCollectionId,
        records: &[UiCollectionRecord],
    ) {
        self.remember_collection_focus();
        let Some(focus) = self.logical_focus.as_ref() else {
            return;
        };
        if self.collection_views[focus.view].collection != collection
            || records.iter().any(|record| record.key == focus.key)
        {
            return;
        }
        let keys = self.logical_keys(focus.view);
        let index = keys.iter().position(|key| key == &focus.key).unwrap_or(0);
        let replacement = keys[index..]
            .iter()
            .chain(keys[..index].iter().rev())
            .find(|key| records.iter().any(|record| &record.key == *key))
            .cloned();
        self.logical_focus = replacement.map(|key| CollectionFocus {
            view: focus.view,
            key,
            local: focus.local,
        });
    }

    pub(crate) fn restore_collection_focus(&mut self, view: usize) {
        let Some(mut focus) = self
            .logical_focus
            .clone()
            .filter(|focus| focus.view == view)
        else {
            return;
        };
        let keys = self.logical_keys(view);
        if !keys.contains(&focus.key) {
            let records = self
                .collection_records(self.collection_views[view].collection)
                .unwrap_or_default();
            let mut parent = records
                .iter()
                .find(|record| record.key == focus.key)
                .and_then(|record| record.parent.as_ref());
            while let Some(key) = parent {
                if keys.contains(key) {
                    focus.key = key.clone();
                    focus.local = 0;
                    self.logical_focus = Some(focus.clone());
                    break;
                }
                parent = records
                    .iter()
                    .find(|record| &record.key == key)
                    .and_then(|record| record.parent.as_ref());
            }
        }
        let Some(projection) = self.collections.projection(view) else {
            return;
        };
        let Some(item) = projection
            .item_of(&focus.key)
            .map(|item| &projection.items[item])
        else {
            return;
        };
        let target = item.root + focus.local.min(item.length - 1);
        if self.focused_node.is_none() {
            let modality = self.focus_modality;
            if crate::systems::focus::focus_target(self.view(), target) == Some(target) {
                crate::systems::focus::seat_focus(self, Some(target), modality);
            }
        }
    }

    pub(crate) fn materialize_collection_target(
        &mut self,
        view: usize,
        key: &UiSelectionKey,
        local: u32,
    ) -> Result<u32, UiCommandError> {
        let collection = self.collection_views[view].collection;
        let records = self.collection_records(collection).unwrap_or_default();
        let record = records
            .iter()
            .find(|record| &record.key == key)
            .ok_or(UiCommandError::UnknownElement)?;
        let mut ancestors = Vec::new();
        if self
            .tree_view_index(self.collection_views[view].element)
            .is_some()
        {
            let mut parent = record.parent.as_ref();
            while let Some(key) = parent {
                ancestors.push(key.clone());
                parent = records
                    .iter()
                    .find(|record| &record.key == key)
                    .and_then(|record| record.parent.as_ref());
            }
        }
        let projection = self
            .collections
            .projection_mut(view)
            .ok_or(UiCommandError::UnknownElement)?;
        for ancestor in ancestors {
            if !projection.expanded.contains(&ancestor) {
                projection.expanded.push(ancestor);
            }
        }
        self.project_collection(collection);
        let element = self.collection_views[view].element;
        let projection = self
            .collections
            .projection(view)
            .ok_or(UiCommandError::UnknownElement)?;
        let index = projection
            .rows
            .heights
            .iter()
            .position(|(known, _)| known == key)
            .ok_or(UiCommandError::UnknownElement)?;
        let top = projection.rows.offsets[index];
        let bottom = top + projection.rows.heights[index].1;
        let node = &self.nodes[element as usize];
        let height = node
            .taffy_node
            .map(|node| self.layout_tree.layout(node).height)
            .unwrap_or(0.0);
        let offset = node.scroll_offset[1];
        let wanted = if top < offset || bottom > offset + height {
            top
        } else {
            offset
        };
        crate::systems::scroll::scroll_to(self, element, [node.scroll_offset[0], wanted]);
        self.project_collection(collection);
        let projection = self
            .collections
            .projection(view)
            .ok_or(UiCommandError::UnknownElement)?;
        let item = &projection.items[projection
            .item_of(key)
            .ok_or(UiCommandError::UnknownElement)?];
        if local >= item.length {
            return Err(UiCommandError::UnknownElement);
        }
        let target = item.root + local;
        // A preceding collection write can reveal an inline control whose
        // cached display is still hidden. Focus must read those writes too.
        crate::systems::style::settle_pending_styles(self);
        Ok(target)
    }
}
