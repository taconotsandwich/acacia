use super::{MountedSelection, MountedUiInstance, UiSelectionKey};
use acacia_ui_api::{UiCommandError, UiSelectionMode};

#[derive(Clone, Debug)]
pub(crate) struct PendingSelection {
    pub(crate) element: u32,
    pub(crate) selection: MountedSelection,
}

impl MountedUiInstance {
    pub(crate) fn validate_selection_binding(
        &self,
        element: u32,
        target: acacia_ui_core::CompiledBindingTarget,
        value: &crate::UiBindingValue,
    ) -> Result<(), UiCommandError> {
        use crate::UiBindingValue as Value;
        use acacia_ui_core::CompiledBindingTarget as Target;
        let selection = match (target, value) {
            (Target::SelectedIndex, Value::Integer(index)) => MountedSelection {
                index: Some(*index),
                keys: Vec::new(),
            },
            (Target::SelectedKey, Value::CollectionKey(key)) => MountedSelection {
                index: None,
                keys: vec![key.clone()],
            },
            (Target::SelectedKeys, Value::CollectionKeys(keys)) => MountedSelection {
                index: None,
                keys: keys.clone(),
            },
            _ => return Ok(()),
        };
        self.normalized_selection(element, selection).map(|_| ())
    }
    pub(crate) fn keyed_view(&self, element: u32) -> Option<usize> {
        self.document
            .collection_views
            .iter()
            .position(|view| view.element == element && view.layout.is_some())
    }

    pub(crate) fn logical_keys(&self, view: usize) -> Vec<UiSelectionKey> {
        let definition = &self.document.collection_views[view];
        let records = self
            .collection_records(definition.collection)
            .unwrap_or_default();
        let Some(projection) = self.collections.projection(view) else {
            return Vec::new();
        };
        let order = if self.tree_view_index(definition.element).is_some() {
            super::tree::order(records, &projection.expanded)
        } else {
            super::table::order(records, projection.sort)
        };
        order
            .into_iter()
            .map(|(index, _)| records[index].key.clone())
            .collect()
    }

    pub(crate) fn normalized_selection(
        &self,
        element: u32,
        mut selection: MountedSelection,
    ) -> Result<MountedSelection, UiCommandError> {
        if crate::systems::controls::select::is_select(self.view(), element) {
            return crate::systems::controls::select::normalize(self.view(), element, selection);
        }
        crate::systems::controls::panels::validate_selection(self.view(), element, &selection)?;
        let Some(view) = self.keyed_view(element) else {
            return Ok(selection);
        };
        let mode = UiSelectionMode::for_element(
            &self.view().node(element).tag,
            self.value_at(element, "selection-mode"),
            self.value_at(element, "multiple"),
        );
        if mode == UiSelectionMode::None {
            return Err(UiCommandError::PropertyNotWritable);
        }
        let keys = self.logical_keys(view);
        let records = self
            .collection_records(self.document.collection_views[view].collection)
            .unwrap_or_default();
        if selection.keys.iter().enumerate().any(|(index, key)| {
            !records.iter().any(|record| &record.key == key)
                || selection.keys[index + 1..].contains(key)
        }) {
            return Err(UiCommandError::WrongValueKind);
        }
        if mode == UiSelectionMode::Multiple {
            return if selection.index.is_none() {
                Ok(selection)
            } else {
                Err(UiCommandError::WrongValueKind)
            };
        }
        if selection.keys.len() > 1 {
            return Err(UiCommandError::WrongValueKind);
        }
        if selection.keys.is_empty() {
            if let Some(index) = selection.index {
                let index = usize::try_from(index).map_err(|_| UiCommandError::WrongValueKind)?;
                selection.keys.push(
                    keys.get(index)
                        .ok_or(UiCommandError::WrongValueKind)?
                        .clone(),
                );
            }
        }
        selection.index = selection
            .keys
            .first()
            .and_then(|key| keys.iter().position(|known| known == key))
            .map(|index| index as i64);
        Ok(selection)
    }

    pub(crate) fn refresh_collection_selection(&mut self, element: u32) {
        let Some(view) = self.keyed_view(element) else {
            return;
        };
        let records = self
            .collection_records(self.document.collection_views[view].collection)
            .unwrap_or_default();
        let mut selection = self.selection_at(element).clone();
        selection
            .keys
            .retain(|key| records.iter().any(|record| &record.key == key));
        selection.index = None;
        self.set_selection_at(element, selection);
    }
}
