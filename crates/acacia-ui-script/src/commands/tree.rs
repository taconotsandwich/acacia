use acacia_core::Entity;
use acacia_events::entity_to_u64;
use acacia_ui_api::{UICollectionKey, UICommandId, UICommandTreeKey, UICommandTreeKeyFlag, UIPresentationCommandData};

use super::UIPresentationCommands;

impl UIPresentationCommands {
    pub fn try_get_tree_expanded(&mut self, element: Entity, key: UICollectionKey) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::TryGetTreeExpanded(UICommandTreeKey {
                command,
                element: entity_to_u64(element),
                key,
            }),
        )
    }

    pub fn try_set_tree_expanded(&mut self, element: Entity, key: UICollectionKey, expanded: bool) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::TrySetTreeExpanded(UICommandTreeKeyFlag {
                command,
                element: entity_to_u64(element),
                key,
                expanded: expanded.into(),
            }),
        )
    }
}
