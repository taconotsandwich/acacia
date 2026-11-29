use super::UiPresentationCommands;
use acacia_ui_api::{
    UiCommandDrawList, UiCommandId, UiDrawRecord, UiElementId, UiPresentationCommandData,
    UiStringRef,
};

impl UiPresentationCommands {
    /// Spell a path's SVG data or a text item's text for a draw record, in
    /// this queue's own arena.
    pub fn draw_text(&mut self, text: &str) -> UiStringRef {
        self.arena.push_str(text)
    }

    /// Replace everything the `<ui-draw>` element `element` draws with
    /// `records`. Shapes paint in this order and text paints over them.
    pub fn replace_draw_list(
        &mut self,
        element: UiElementId,
        records: &[UiDrawRecord],
    ) -> UiCommandId {
        let command = self.claim();
        let records = self.arena.push_slice(records);
        self.push(
            command,
            UiPresentationCommandData::ReplaceDrawList(UiCommandDrawList {
                command,
                element,
                records,
            }),
        )
    }
}
