use acacia_ui::script::{UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{UiCommandId, UiCommandResultValueData, UiElementId};
use std::collections::BTreeMap;

#[derive(Clone, Default)]
pub struct CollectionElements {
    pending: Vec<(String, UiCommandId)>,
    resolved: BTreeMap<String, UiElementId>,
}

impl CollectionElements {
    pub fn get(&self, slot: &str) -> Option<UiElementId> {
        self.resolved.get(slot).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, UiElementId)> {
        self.resolved
            .iter()
            .map(|(slot, element)| (slot.as_str(), *element))
    }

    pub fn poll(&mut self, snapshot: &UiPresentationSnapshot) -> Vec<UiElementId> {
        let mut found = Vec::new();
        self.pending.retain(|(key, command)| {
            let Some(result) = snapshot.result(*command) else {
                return true;
            };
            if let Ok(UiCommandResultValueData::Element(element)) = result.value.data() {
                self.resolved.insert(key.clone(), element);
                found.push(element);
            }
            false
        });
        found
    }

    pub fn clear(&mut self, commands: &mut UiPresentationCommands) {
        for element in self.resolved.values() {
            commands.release_access(*element);
        }
        self.resolved.clear();
        self.pending.clear();
    }

    pub fn request(
        &mut self,
        commands: &mut UiPresentationCommands,
        view: UiElementId,
        slot: String,
        key: &str,
        local_id: &str,
        changed: bool,
    ) {
        if self.pending.iter().any(|(pending, _)| pending == &slot) {
            return;
        }
        if !changed && self.resolved.contains_key(&slot) {
            return;
        }
        if let Some(old) = self.resolved.remove(&slot) {
            commands.release_access(old);
        }
        let key = commands.text_key(key);
        self.pending
            .push((slot, commands.find_collection_item(view, key, local_id)));
    }

    pub fn retain(
        &mut self,
        commands: &mut UiPresentationCommands,
        mut keep: impl FnMut(&str, UiElementId, &mut UiPresentationCommands) -> bool,
    ) {
        self.resolved.retain(|key, element| {
            if keep(key, *element, commands) {
                true
            } else {
                commands.release_access(*element);
                false
            }
        });
    }
}
