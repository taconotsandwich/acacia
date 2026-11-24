use std::ops::Range;

use super::UiPresentationCommands;
use acacia_ui_api::{
    UiCommandId, UiCommandTargetProperty, UiCommandTargetValue, UiElementId,
    UiPresentationCommandData, UiPropertyId, UiPropertyValue, UiPropertyValueData, UiRange,
};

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
        UiPropertyValue::new(UiPropertyValueData::RangeList(
            self.arena.push_slice(&records),
        ))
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
