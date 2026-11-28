use acacia_ui::script::{UiPresentationCommands, UiPresentationSnapshot};
use acacia_ui_api::{
    UiCommandId, UiCommandResultValueData, UiElementId, UiPropertyId, UiPropertyValue,
    UiPropertyValueData,
};
use std::collections::BTreeMap;

#[derive(Clone, Default)]
pub struct CollectionElements {
    pending: Vec<(String, UiCommandId)>,
    resolved: BTreeMap<String, UiElementId>,
    /// Elements a fresh look-up no longer answers with, released once the
    /// collection next writes the frame's commands.
    replaced: Vec<UiElementId>,
    /// The styles each resolved element was last sent, by its identity, so an
    /// update that sends the same value again sends nothing.
    sent: Sent,
}

type Sent = BTreeMap<(u64, u32), Vec<(UiPropertyId, UiPropertyValue)>>;

/// Somewhere a style can be written: straight onto the frame's commands, or
/// onto a collection's elements, which skip a value they already hold.
pub trait SetStyle {
    fn set(&mut self, element: UiElementId, property: UiPropertyId, value: UiPropertyValue);
}

impl SetStyle for UiPresentationCommands {
    fn set(&mut self, element: UiElementId, property: UiPropertyId, value: UiPropertyValue) {
        UiPresentationCommands::set(self, element, property, value);
    }
}

/// The frame's commands, as an update of a collection's elements writes them.
pub struct CollectionCommands<'a> {
    commands: &'a mut UiPresentationCommands,
    sent: &'a mut Sent,
}

impl SetStyle for CollectionCommands<'_> {
    fn set(&mut self, element: UiElementId, property: UiPropertyId, value: UiPropertyValue) {
        // A value that names bytes in the frame's arena compares by where they
        // sat, which says nothing about what the same place holds next frame,
        // so only a value that carries everything it says is remembered.
        if self_contained(&value) {
            let sent = self.sent.entry(identity(element)).or_default();
            match sent.iter_mut().find(|(held, _)| *held == property) {
                Some((_, held)) if *held == value => return,
                Some((_, held)) => *held = value,
                None => sent.push((property, value)),
            }
        }
        self.commands.set(element, property, value);
    }
}

fn self_contained(value: &UiPropertyValue) -> bool {
    matches!(
        value.data(),
        Ok(UiPropertyValueData::Keyword(_)
            | UiPropertyValueData::Boolean(_)
            | UiPropertyValueData::Integer(_)
            | UiPropertyValueData::Number(_)
            | UiPropertyValueData::LengthPercentage(_)
            | UiPropertyValueData::Angle(_)
            | UiPropertyValueData::Duration(_)
            | UiPropertyValueData::Color(_)
            | UiPropertyValueData::AssetId(_)
            | UiPropertyValueData::Position2(_))
    )
}

fn identity(element: UiElementId) -> (u64, u32) {
    (element.slot, element.generation)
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
            let element = match result.value.data() {
                Ok(UiCommandResultValueData::Element(element)) => Some(element),
                _ => None,
            };
            let held = match element {
                Some(element) => self.resolved.insert(key.clone(), element),
                None => self.resolved.remove(key),
            };
            if held != element {
                if let Some(held) = held {
                    self.sent.remove(&identity(held));
                    self.replaced.push(held);
                }
                found.extend(element);
            }
            false
        });
        found
    }

    pub fn clear(&mut self, commands: &mut UiPresentationCommands) {
        self.release_replaced(commands);
        for element in self.resolved.values() {
            commands.release_access(*element);
        }
        self.resolved.clear();
        self.pending.clear();
        self.sent.clear();
    }

    /// Look `slot`'s element up, again when `changed`. An element already
    /// found stays held until the look-up answers: a row update mostly leaves
    /// the same element behind it, and releasing it first would drop it from
    /// the snapshot until then.
    pub fn request(
        &mut self,
        commands: &mut UiPresentationCommands,
        view: UiElementId,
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

    /// Keep the elements `keep` answers true for, releasing the rest. What
    /// `keep` styles its element with goes through the collection, so a value
    /// the element already holds is not sent again.
    pub fn retain(
        &mut self,
        commands: &mut UiPresentationCommands,
        mut keep: impl FnMut(&str, UiElementId, &mut CollectionCommands<'_>) -> bool,
    ) {
        self.release_replaced(commands);
        let mut writes = CollectionCommands {
            commands,
            sent: &mut self.sent,
        };
        self.resolved.retain(|key, element| {
            if keep(key, *element, &mut writes) {
                true
            } else {
                writes.commands.release_access(*element);
                writes.sent.remove(&identity(*element));
                false
            }
        });
    }

    fn release_replaced(&mut self, commands: &mut UiPresentationCommands) {
        for element in self.replaced.drain(..) {
            commands.release_access(element);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ui_api::{
        UiLengthPercentage, UiPropertyValue, UiPropertyValueData, UiTransformList, UiTransformOp,
        UiTransformOpData, UiTransformScale,
    };

    fn width(percent: f32) -> UiPropertyValue {
        UiPropertyValue::new(UiPropertyValueData::LengthPercentage(
            UiLengthPercentage::percent(percent),
        ))
    }

    /// Run one update that gives every resolved element `value` as its width,
    /// answering how many commands it queued.
    fn update(
        elements: &mut CollectionElements,
        commands: &mut UiPresentationCommands,
        value: UiPropertyValue,
    ) -> usize {
        elements.retain(commands, |_, element, commands| {
            commands.set(
                element,
                acacia_ui_style::longhand_id("width").unwrap(),
                value,
            );
            true
        });
        commands.take().0.len()
    }

    #[test]
    fn an_unchanged_update_issues_no_style_commands() {
        let mut commands = UiPresentationCommands::new();
        let mut elements = CollectionElements::default();
        elements
            .resolved
            .insert("row".into(), UiElementId::new(7, 1));
        assert_eq!(update(&mut elements, &mut commands, width(40.0)), 1);
        assert_eq!(
            update(&mut elements, &mut commands, width(40.0)),
            0,
            "an element already holding the value is not sent it again"
        );
        assert_eq!(update(&mut elements, &mut commands, width(60.0)), 1);
    }

    #[test]
    fn an_element_found_again_is_sent_its_style_again() {
        let mut commands = UiPresentationCommands::new();
        let mut elements = CollectionElements::default();
        elements
            .resolved
            .insert("row".into(), UiElementId::new(7, 1));
        update(&mut elements, &mut commands, width(40.0));
        elements.clear(&mut commands);
        elements
            .resolved
            .insert("row".into(), UiElementId::new(7, 1));
        assert_eq!(update(&mut elements, &mut commands, width(40.0)), 1);
    }

    #[test]
    fn a_style_naming_the_arena_is_always_sent() {
        let mut commands = UiPresentationCommands::new();
        let mut elements = CollectionElements::default();
        elements
            .resolved
            .insert("row".into(), UiElementId::new(7, 1));
        let transform = acacia_ui_style::longhand_id("transform").unwrap();
        for _ in 0..2 {
            let value = commands.style_value(|arena| {
                let operations = arena.push_slice(&[UiTransformOp::new(UiTransformOpData::Scale(
                    UiTransformScale { x: 2.0, y: 2.0 },
                ))]);
                UiPropertyValue::new(UiPropertyValueData::TransformList(UiTransformList {
                    operations,
                }))
            });
            elements.retain(&mut commands, |_, element, commands| {
                commands.set(element, transform, value);
                true
            });
            assert_eq!(commands.take().0.len(), 1);
        }
    }
}
