use super::UiPresentationCommands;
use acacia_ui_api::{
    UiCommandId, UiCommandTargetMaterialProperty, UiCommandTargetMaterialValue, UiCommandTargetProperty,
    UiCommandTargetValue, UiElementId, UiPresentationCommandData, UiPropertyId, UiPropertyValue, UiPropertyValueData,
    UiRange, UiValue,
};
use std::ops::Range;

impl UiPresentationCommands {
    /// Spell `text` as a property value, interned in this queue's arena.
    pub fn text_property(&mut self, text: &str) -> UiPropertyValue {
        UiPropertyValue::new(UiPropertyValueData::String(self.arena.push_str(text)))
    }

    /// Spell `ranges` as a property value: each a run of UTF-8 byte offsets
    /// and the class it carries, the records and their class names interned
    /// in this queue's arena.
    pub fn ranges_property(&mut self, ranges: &[(Range<u32>, &str)]) -> UiPropertyValue {
        let records: Vec<UiRange> = ranges
            .iter()
            .map(|(range, class)| UiRange {
                start: range.start,
                end: range.end,
                class: self.arena.push_str(class),
            })
            .collect();
        UiPropertyValue::new(UiPropertyValueData::RangeList(self.arena.push_slice(&records)))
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
    pub fn set(&mut self, element: UiElementId, property: UiPropertyId, value: UiPropertyValue) -> UiCommandId {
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

    /// Read one custom material property of an element.
    pub fn get_material_property(&mut self, element: UiElementId, property: &str) -> UiCommandId {
        let command = self.claim();
        let property = self.arena.push_str(property);
        self.push(
            command,
            UiPresentationCommandData::TryGetMaterialProperty(UiCommandTargetMaterialProperty {
                command,
                element,
                property,
            }),
        )
    }

    /// Write one custom material property of an element.
    pub fn set_material_property(&mut self, element: UiElementId, property: &str, value: UiValue) -> UiCommandId {
        let command = self.claim();
        let property = self.arena.push_str(property);
        self.push(
            command,
            UiPresentationCommandData::TrySetMaterialProperty(UiCommandTargetMaterialValue {
                command,
                element,
                property,
                value,
            }),
        )
    }

    /// Hand one custom material property of an element back to its stylesheet or asset default.
    pub fn clear_material_property(&mut self, element: UiElementId, property: &str) -> UiCommandId {
        let command = self.claim();
        let property = self.arena.push_str(property);
        self.push(
            command,
            UiPresentationCommandData::TryClearMaterialProperty(UiCommandTargetMaterialProperty {
                command,
                element,
                property,
            }),
        )
    }
}
