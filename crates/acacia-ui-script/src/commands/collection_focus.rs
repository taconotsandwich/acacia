use acacia_core::Entity;
use acacia_events::entity_to_u64;
use acacia_ui_api::{UICollectionKey, UICommandCollectionFocus, UICommandId, UIPresentationCommandData};

use super::UIPresentationCommands;

impl UIPresentationCommands {
    pub fn try_focus_collection_item(&mut self, element: Entity, key: UICollectionKey, local_id: &str) -> UICommandId {
        let command = self.claim();
        let local_id = self.arena.push_str(local_id);
        self.push(
            command,
            UIPresentationCommandData::TryFocusCollectionItem(UICommandCollectionFocus {
                command,
                element: entity_to_u64(element),
                key,
                local_id,
            }),
        )
    }
}
