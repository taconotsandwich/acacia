use super::UIPresentationCommands;
use acacia_ui_api::{
    UICommandDrawList, UICommandId, UIDrawRecord, UIElementId, UIPresentationCommandData, UIStringRef,
};

impl UIPresentationCommands {
    /// Spell a path's SVG data or a text item's text for a draw record, in
    /// this queue's own arena.
    pub fn draw_text(&mut self, text: &str) -> UIStringRef {
        self.arena.push_str(text)
    }

    /// Replace everything the `<canvas>` element `element` draws with
    /// `records`. Shapes paint in this order and text paints over them.
    pub fn replace_draw_list(&mut self, element: UIElementId, records: &[UIDrawRecord]) -> UICommandId {
        let command = self.claim();
        let records = self.arena.push_slice(records);
        self.push(
            command,
            UIPresentationCommandData::ReplaceDrawList(UICommandDrawList {
                command,
                element,
                records,
            }),
        )
    }
}
