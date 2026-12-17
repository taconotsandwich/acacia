use std::ops::Range;

use super::UIPresentationCommands;
use acacia_ui_api::{
    UICommandId, UICommandTargetText, UIElementId, UIPresentationCommandData, UIPropertyId, UIPropertyValue,
    UIPropertyValueData, UIStringRef, UITextRange,
};

impl UIPresentationCommands {
    /// Read the field's text selection as UTF-8 byte offsets.
    pub fn get_text_selection(&mut self, element: UIElementId) -> UICommandId {
        self.get_control(element, UIPropertyId::TEXT_SELECTION)
    }

    /// Select from `anchor` to `focus`, UTF-8 byte offsets of the field's
    /// value; the caret is at `focus`.
    pub fn set_text_selection(&mut self, element: UIElementId, anchor: u32, focus: u32) -> UICommandId {
        let range = UITextRange {
            start: anchor,
            end: focus,
            class: UIStringRef::EMPTY,
        };
        self.set_control(
            element,
            UIPropertyId::TEXT_SELECTION,
            UIPropertyValue::new(UIPropertyValueData::Range(range)),
        )
    }

    /// Highlight UTF-8 byte ranges in the field with authored CSS classes.
    pub fn set_text_ranges(&mut self, element: UIElementId, ranges: &[(Range<u32>, &str)]) -> UICommandId {
        let records: Vec<UITextRange> = ranges
            .iter()
            .map(|(range, class)| UITextRange {
                start: range.start,
                end: range.end,
                class: self.arena.push_str(class),
            })
            .collect();
        let value = UIPropertyValue::new(UIPropertyValueData::RangeList(self.arena.push_slice(&records)));
        self.set_control(element, UIPropertyId::TEXT_RANGES, value)
    }

    /// Put `text` in place of what the field has selected, as typing does.
    pub fn try_replace_selection(&mut self, element: UIElementId, text: &str) -> UICommandId {
        let command = self.claim();
        let text = self.arena.push_str(text);
        self.push(
            command,
            UIPresentationCommandData::TryReplaceSelection(UICommandTargetText { command, element, text }),
        )
    }
}
