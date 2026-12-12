use std::ops::Range;

use super::UiPresentationCommands;
use acacia_ui_api::{
    UiCommandId, UiCommandTargetText, UiElementId, UiPresentationCommandData, UiPropertyId, UiPropertyValue,
    UiPropertyValueData, UiRange, UiStringRef,
};

impl UiPresentationCommands {
    /// Read the field's text selection as UTF-8 byte offsets.
    pub fn get_text_selection(&mut self, element: UiElementId) -> UiCommandId {
        self.get_control(element, UiPropertyId::TEXT_SELECTION)
    }

    /// Select from `anchor` to `focus`, UTF-8 byte offsets of the field's
    /// value; the caret is at `focus`.
    pub fn set_text_selection(&mut self, element: UiElementId, anchor: u32, focus: u32) -> UiCommandId {
        let range = UiRange {
            start: anchor,
            end: focus,
            class: UiStringRef::EMPTY,
        };
        self.set_control(
            element,
            UiPropertyId::TEXT_SELECTION,
            UiPropertyValue::new(UiPropertyValueData::Range(range)),
        )
    }

    /// Highlight UTF-8 byte ranges in the field with authored CSS classes.
    pub fn set_text_ranges(&mut self, element: UiElementId, ranges: &[(Range<u32>, &str)]) -> UiCommandId {
        let records: Vec<UiRange> = ranges
            .iter()
            .map(|(range, class)| UiRange {
                start: range.start,
                end: range.end,
                class: self.arena.push_str(class),
            })
            .collect();
        let value = UiPropertyValue::new(UiPropertyValueData::RangeList(self.arena.push_slice(&records)));
        self.set_control(element, UiPropertyId::TEXT_RANGES, value)
    }

    /// Put `text` in place of what the field has selected, as typing does.
    pub fn try_replace_selection(&mut self, element: UiElementId, text: &str) -> UiCommandId {
        let command = self.claim();
        let text = self.arena.push_str(text);
        self.push(
            command,
            UiPresentationCommandData::TryReplaceSelection(UiCommandTargetText { command, element, text }),
        )
    }
}
