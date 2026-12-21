use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::UICommandError;

use super::{MountedUIInstance, UICollectionRecord, UISelectionKey};
use crate::components::{UIElement, UILayoutState};
use crate::ecs_dom::UIWorldViews;

pub(crate) struct PendingFocus {
    pub previous: Option<crate::UIActionSource>,
    pub next: Option<crate::UIActionSource>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CollectionFocus {
    pub view: usize,
    pub key: UISelectionKey,
    pub local: u32,
}

impl MountedUIInstance {
    /// Note where the focus change just published left focus.
    pub(crate) fn note_focus_arrival(&self, arrival: Option<acacia_ui_api::UIElementId>) {
        *self
            .focus_arrival
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = arrival;
    }

    /// Where the latest focus change since the last call left focus.
    pub(crate) fn take_focus_arrival(&self) -> Option<acacia_ui_api::UIElementId> {
        self.focus_arrival
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
    }

    pub(super) fn record_collection_focus(&mut self, world: &World, previous: Option<crate::UIActionSource>) {
        let next = self
            .focused_node
            .map(|node| crate::UIActionSource::new(world, self, node));
        if previous.as_ref().map(|source| source.element) == next.as_ref().map(|source| source.element) {
            return;
        }
        if let Some(pending) = &mut self.pending_focus {
            pending.next = next;
        } else {
            self.pending_focus = Some(PendingFocus { previous, next });
        }
    }

    pub fn collection_focus_at(&self, world: &World, node: Entity) -> Option<CollectionFocus> {
        let (view, item) = self.projected_item(node)?;
        self.collection_views[view].overscan?;
        let projection = self.collections.projection(view)?;
        let projected = &projection.mounted[item].1;
        let local = projected.offset_of(node)?;
        Some(CollectionFocus {
            view,
            key: world.get::<UIElement>(projected.root)?.item_key.clone()?,
            local,
        })
    }

    pub(crate) fn remember_collection_focus(&mut self, world: &World) {
        if self.logical_focus.is_none() {
            self.logical_focus = self.focused_node.and_then(|node| self.collection_focus_at(world, node));
        }
    }

    pub(crate) fn remap_removed_focus(
        &mut self,
        world: &World,
        collection: acacia_ui_api::UICollectionId,
        records: &[UICollectionRecord],
    ) {
        self.remember_collection_focus(world);
        let Some(focus) = self.logical_focus.as_ref() else {
            return;
        };
        if self.collection_views[focus.view].collection != collection
            || records.iter().any(|record| record.key == focus.key)
        {
            return;
        }
        let keys = self.logical_keys(world, focus.view);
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

    pub(crate) fn restore_collection_focus(&mut self, world: &mut World, view: usize) {
        let Some(mut focus) = self.logical_focus.clone().filter(|focus| focus.view == view) else {
            return;
        };
        let keys = self.logical_keys(world, view);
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
        let Some(item) = projection.item_of(&focus.key).map(|item| &projection.mounted[item].1) else {
            return;
        };
        if item.nodes.is_empty() {
            return;
        }
        let target = item.nodes[(focus.local as usize).min(item.nodes.len() - 1)];
        if self.focused_node.is_none() {
            let modality = self.focus_modality;
            let focusable = {
                let views = UIWorldViews::new(world);
                crate::systems::focus::focus_target(views.tree(self), target) == Some(target)
            };
            if focusable {
                crate::systems::focus::seat_focus(world, self, Some(target), modality);
            }
        }
    }

    pub fn materialize_collection_target(
        &mut self,
        world: &mut World,
        view: usize,
        key: &UISelectionKey,
        local: u32,
    ) -> Result<Entity, UICommandError> {
        let collection = self.collection_views[view].collection;
        let records = self.collection_records(collection).unwrap_or_default();
        let record = records
            .iter()
            .find(|record| &record.key == key)
            .ok_or(UICommandError::UnknownElement)?;
        let mut ancestors = Vec::new();
        if self
            .tree_view_index(world, self.collection_views[view].element)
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
            .ok_or(UICommandError::UnknownElement)?;
        for ancestor in ancestors {
            if !projection.expanded.contains(&ancestor) {
                projection.expanded.push(ancestor);
            }
        }
        self.project_collection(world, collection);
        let element = self.collection_views[view].element;
        let projection = self
            .collections
            .projection(view)
            .ok_or(UICommandError::UnknownElement)?;
        let index = projection
            .rows
            .heights
            .iter()
            .position(|(known, _)| known == key)
            .ok_or(UICommandError::UnknownElement)?;
        let top = projection.rows.offsets[index];
        let bottom = top + projection.rows.heights[index].1;
        let (height, scroll_x, scroll_y) = {
            let layout = world.get::<UILayoutState>(element);
            let height = layout
                .as_ref()
                .and_then(|l| l.taffy_node)
                .map(|node| self.layout_tree.layout(node).height)
                .unwrap_or(0.0);
            let scroll = layout.as_ref().map_or([0.0, 0.0], |l| l.scroll_offset);
            (height, scroll[0], scroll[1])
        };
        let wanted = if top < scroll_y || bottom > scroll_y + height {
            top
        } else {
            scroll_y
        };
        crate::systems::scroll::scroll_to(world, self, element, [scroll_x, wanted]);
        self.project_collection(world, collection);
        let projection = self
            .collections
            .projection(view)
            .ok_or(UICommandError::UnknownElement)?;
        let item = &projection.mounted[projection.item_of(key).ok_or(UICommandError::UnknownElement)?].1;
        let target = *item.nodes.get(local as usize).ok_or(UICommandError::UnknownElement)?;
        crate::systems::style::settle_pending_styles(world, self);
        Ok(target)
    }
}
