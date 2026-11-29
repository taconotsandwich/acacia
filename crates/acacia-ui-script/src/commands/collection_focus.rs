use super::UiPresentationCommands;
use acacia_ui_api::{
    UiCollectionKey, UiCommandCollectionFocus, UiCommandId, UiElementId, UiPresentationCommandData,
};

impl UiPresentationCommands {
    pub fn try_focus_collection_item(
        &mut self,
        element: UiElementId,
        key: UiCollectionKey,
        local_id: &str,
    ) -> UiCommandId {
        let command = self.claim();
        let local_id = self.arena.push_str(local_id);
        self.push(
            command,
            UiPresentationCommandData::TryFocusCollectionItem(UiCommandCollectionFocus {
                command,
                element,
                key,
                local_id,
            }),
        )
    }
}
