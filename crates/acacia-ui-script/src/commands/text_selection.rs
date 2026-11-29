use super::UiPresentationCommands;
use acacia_ui_api::{
    UiCommandId, UiCommandTargetText, UiElementId, UiPresentationCommandData, UiPropertyId,
    UiPropertyValue, UiPropertyValueData, UiRange, UiStringRef,
};

impl UiPresentationCommands {
    /// Select from `anchor` to `focus`, UTF-8 byte offsets of the field's
    /// value; the caret is at `focus`.
    pub fn set_text_selection(
        &mut self,
        element: UiElementId,
        anchor: u32,
        focus: u32,
    ) -> UiCommandId {
        let range = UiRange {
            start: anchor,
            end: focus,
            class: UiStringRef::EMPTY,
        };
        self.set(
            element,
            UiPropertyId::TEXT_SELECTION,
            UiPropertyValue::new(UiPropertyValueData::Range(range)),
        )
    }

    /// Put `text` in place of what the field has selected, as typing does.
    pub fn try_replace_selection(&mut self, element: UiElementId, text: &str) -> UiCommandId {
        let command = self.claim();
        let text = self.arena.push_str(text);
        self.push(
            command,
            UiPresentationCommandData::TryReplaceSelection(UiCommandTargetText {
                command,
                element,
                text,
            }),
        )
    }
}
