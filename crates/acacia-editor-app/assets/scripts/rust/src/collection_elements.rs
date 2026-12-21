use acacia_core::Entity;
use acacia_ui_api::{UICommandId, UICommandResultValueData};
use acacia_ui_script::{UIPresentationCommands, UIPresentationSnapshot};
use std::collections::BTreeMap;

#[derive(Clone, Default)]
pub struct CollectionElements {
    pending: Vec<(String, UICommandId)>,
    resolved: BTreeMap<String, Entity>,
    /// Elements a fresh look-up no longer answers with, released once the
    /// collection next writes the frame's commands.
    replaced: Vec<Entity>,
}

impl CollectionElements {
    pub fn get(&self, slot: &str) -> Option<Entity> {
        self.resolved.get(slot).copied()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, Entity)> {
        self.resolved.iter().map(|(slot, element)| (slot.as_str(), *element))
    }

    pub fn poll(&mut self, snapshot: &UIPresentationSnapshot) -> Vec<Entity> {
        let mut found = Vec::new();
        self.pending.retain(|(key, command)| {
            let Some(result) = snapshot.result(*command) else {
                return true;
            };
            let element = match result.value.data() {
                Ok(UICommandResultValueData::Element(bits)) => Some(crate::elements::wire_to_entity(bits)),
                _ => None,
            };
            let held = match element {
                Some(element) => self.resolved.insert(key.clone(), element),
                None => self.resolved.remove(key),
            };
            if held != element {
                if let Some(held) = held {
                    self.replaced.push(held);
                }
                found.extend(element);
            }
            false
        });
        found
    }

    pub fn clear(&mut self, commands: &mut UIPresentationCommands) {
        self.release_replaced(commands);
        for element in self.resolved.values() {
            commands.release_access(*element);
        }
        self.resolved.clear();
        self.pending.clear();
    }

    /// Look `slot`'s element up, again when `changed`. An element already
    /// found stays held until the look-up answers: a row update mostly leaves
    /// the same element behind it, and releasing it first would drop it from
    /// the snapshot until then.
    pub fn request(
        &mut self,
        commands: &mut UIPresentationCommands,
        view: Entity,
        slot: String,
        key: &str,
        local_id: &str,
        changed: bool,
    ) {
        self.release_replaced(commands);
        if self.pending.iter().any(|(pending, _)| pending == &slot) {
            return;
        }
        if !changed && self.resolved.contains_key(&slot) {
            return;
        }
        let key = commands.text_key(key);
        self.pending
            .push((slot, commands.find_collection_item(view, key, local_id)));
    }

    /// Keep the elements `keep` answers true for, releasing the rest.
    pub fn retain(&mut self, commands: &mut UIPresentationCommands, mut keep: impl FnMut(&str, Entity) -> bool) {
        self.release_replaced(commands);
        self.resolved.retain(|key, element| {
            if keep(key, *element) {
                true
            } else {
                commands.release_access(*element);
                false
            }
        });
    }

    fn release_replaced(&mut self, commands: &mut UIPresentationCommands) {
        for element in self.replaced.drain(..) {
            commands.release_access(element);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retain_releases_dropped_elements_and_keeps_matching_ones() {
        let mut commands = UIPresentationCommands::new();
        let mut elements = CollectionElements::default();
        let kept = Entity::new(7, 1);
        let dropped = Entity::new(9, 2);
        commands.declare_access(kept);
        commands.declare_access(dropped);
        elements.resolved.insert("keep".into(), kept);
        elements.resolved.insert("drop".into(), dropped);

        elements.retain(&mut commands, |slot, _| slot == "keep");

        assert_eq!(elements.get("keep"), Some(kept));
        assert_eq!(elements.get("drop"), None);
        assert!(commands.declares(kept));
        assert!(!commands.declares(dropped));
    }

    #[test]
    fn clear_releases_every_resolved_and_replaced_element() {
        let mut commands = UIPresentationCommands::new();
        let mut elements = CollectionElements::default();
        let held = Entity::new(3, 1);
        let replaced = Entity::new(5, 1);
        commands.declare_access(held);
        commands.declare_access(replaced);
        elements.resolved.insert("row".into(), held);
        elements.replaced.push(replaced);

        elements.clear(&mut commands);

        assert_eq!(elements.get("row"), None);
        assert!(commands.declared_access().is_empty());
    }

    #[test]
    fn wire_to_entity_decodes_live_and_zero_bits() {
        assert_eq!(crate::elements::wire_to_entity(0), Entity::PLACEHOLDER);
        assert_eq!(crate::elements::wire_to_entity((2_u64 << 32) | 9), Entity::new(9, 2));
    }
}
