use super::UiPresentationCommands;
use acacia_ui_api::{
    UiCommandId, UiCommandTargetProperty, UiCommandTargetValue, UiElementId,
    UiPresentationCommandData, UiPropertyId, UiPropertyValue, UiPropertyValueData,
};

impl UiPresentationCommands {
    /// Spell `text` as a property value, interned in this queue's arena.
    pub fn text_property(&mut self, text: &str) -> UiPropertyValue {
        UiPropertyValue::new(UiPropertyValueData::String(self.arena.push_str(text)))
    }

    /// Read one property of an element.
    pub fn get(&mut self, element: UiElementId, property: UiPropertyId) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TryGet(UiCommandTargetProperty {
                command,
                element,
                property,
            }),
        )
    }

    /// Write one property of an element.
    pub fn set(
        &mut self,
        element: UiElementId,
        property: UiPropertyId,
        value: UiPropertyValue,
    ) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TrySet(UiCommandTargetValue {
                command,
                element,
                property,
                value,
            }),
        )
    }

    /// Hand one property of an element back to what it would be unwritten.
    pub fn clear(&mut self, element: UiElementId, property: UiPropertyId) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TryClear(UiCommandTargetProperty {
                command,
                element,
                property,
            }),
        )
    }
}
