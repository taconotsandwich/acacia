use super::UIPresentationCommands;
use acacia_ui_api::{UICollectionKey, UICommandCollectionFocus, UICommandId, UIElementId, UIPresentationCommandData};

impl UIPresentationCommands {
    pub fn try_focus_collection_item(
        &mut self,
        element: UIElementId,
        key: UICollectionKey,
        local_id: &str,
    ) -> UICommandId {
        let command = self.claim();
        let local_id = self.arena.push_str(local_id);
        self.push(
            command,
            UIPresentationCommandData::TryFocusCollectionItem(UICommandCollectionFocus {
                command,
                element,
                key,
                local_id,
            }),
        )
    }
}
