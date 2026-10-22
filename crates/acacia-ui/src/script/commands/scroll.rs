use super::UiPresentationCommands;
use acacia_ui_api::{UiCommandId, UiCommandScrollOffset, UiElementId, UiPresentationCommandData};

impl UiPresentationCommands {
    /// Scroll within the container's extent without moving keyboard focus.
    pub fn set_scroll_offset(&mut self, element: UiElementId, offset: [f32; 2]) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TrySetScrollOffset(UiCommandScrollOffset {
                command,
                element,
                x: offset[0],
                y: offset[1],
            }),
        )
    }
}
