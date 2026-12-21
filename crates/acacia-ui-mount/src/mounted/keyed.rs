use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UICommandError, UIElementId, UIPropertyId, UISelectionMode};

use super::{MountedSelection, MountedUIInstance, UISelectionKey};
use crate::ecs_dom::UIWorldViews;

#[derive(Clone, Debug)]
pub(crate) struct PendingSelection {
    pub element: Entity,
    pub id: UIElementId,
    pub selection: MountedSelection,
}

impl MountedUIInstance {
    pub(crate) fn validate_selection_binding(
        &self,
        world: &World,
        element: Entity,
        target: UIPropertyId,
        value: &crate::UIBindingValue,
    ) -> Result<(), UICommandError> {
        use crate::UIBindingValue as BindingValue;
        use acacia_value::Value;
        let selection = match (target, value) {
            (UIPropertyId::SELECTED_INDEX, BindingValue::Value(Value::Int(index))) => MountedSelection {
                index: Some(*index),
                keys: Vec::new(),
            },
            (UIPropertyId::SELECTED_KEY, BindingValue::CollectionKey(key)) => MountedSelection {
                index: None,
                keys: vec![key.clone()],
            },
            (UIPropertyId::SELECTED_KEYS, BindingValue::CollectionKeys(keys)) => MountedSelection {
                index: None,
                keys: keys.clone(),
            },
            _ => return Ok(()),
        };
        self.normalized_selection(world, element, selection).map(|_| ())
    }

    pub fn keyed_view(&self, element: Entity) -> Option<usize> {
        self.collection_views
            .iter()
            .position(|view| view.element == element && view.overscan.is_some())
    }

    pub fn logical_keys(&self, world: &World, view: usize) -> Vec<UISelectionKey> {
        let definition = &self.collection_views[view];
        let records = self.collection_records(definition.collection).unwrap_or_default();
        let Some(projection) = self.collections.projection(view) else {
            return Vec::new();
        };
        let order = if self.tree_view_index(world, definition.element).is_some() {
            super::tree::order(records, &projection.expanded)
        } else {
            super::table::order(records, projection.sort)
        };
        order.into_iter().map(|(index, _)| records[index].key.clone()).collect()
    }

    pub(crate) fn normalized_selection(
        &self,
        world: &World,
        element: Entity,
        mut selection: MountedSelection,
    ) -> Result<MountedSelection, UICommandError> {
        let mode = {
            let views = UIWorldViews::new(world);
            let tree = views.tree(self);
            if crate::systems::controls::select::is_select(tree, element) {
                return crate::systems::controls::select::normalize(tree, element, selection);
            }
            crate::systems::controls::panels::validate_selection(tree, element, &selection)?;
            let Some(view) = self.keyed_view(element) else {
                return Ok(selection);
            };
            let mode = UISelectionMode::for_element(
                tree.tag(element),
                tree.value(element, acacia_ui_api::SELECTION_MODE_ATTRIBUTE),
                tree.value(element, "multiple"),
            );
            (view, mode)
        };
        let (view, mode) = mode;
        if mode == UISelectionMode::None {
            return Err(UICommandError::PropertyNotWritable);
        }
        let keys = self.logical_keys(world, view);
        let records = self
            .collection_records(self.collection_views[view].collection)
            .unwrap_or_default();
        if selection.keys.iter().enumerate().any(|(index, key)| {
            !records.iter().any(|record| &record.key == key) || selection.keys[index + 1..].contains(key)
        }) {
            return Err(UICommandError::WrongValueKind);
        }
        if mode == UISelectionMode::Multiple {
            return if selection.index.is_none() {
                Ok(selection)
            } else {
                Err(UICommandError::WrongValueKind)
            };
        }
        if selection.keys.len() > 1 {
            return Err(UICommandError::WrongValueKind);
        }
        if selection.keys.is_empty()
            && let Some(index) = selection.index
        {
            let index = usize::try_from(index).map_err(|_| UICommandError::WrongValueKind)?;
            selection
                .keys
                .push(keys.get(index).ok_or(UICommandError::WrongValueKind)?.clone());
        }
        selection.index = selection
            .keys
            .first()
            .and_then(|key| keys.iter().position(|known| known == key))
            .map(|index| index as i64);
        Ok(selection)
    }

    pub(crate) fn refresh_collection_selection(&mut self, world: &mut World, element: Entity) {
        let Some(view) = self.keyed_view(element) else {
            return;
        };
        let records = self
            .collection_records(self.collection_views[view].collection)
            .unwrap_or_default();
        let mut selection = self.selection_at(world, element);
        selection
            .keys
            .retain(|key| records.iter().any(|record| &record.key == key));
        selection.index = None;
        self.set_selection_slot(world, element, selection);
        self.sync_selection_aria(world, element);
    }
}
