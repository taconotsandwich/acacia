use super::UiPresentationCommands;
use acacia_ui_api::{
    UiCollectionKey, UiCommandId, UiCommandTreeKey, UiCommandTreeKeyFlag, UiElementId,
    UiPresentationCommandData,
};

impl UiPresentationCommands {
    pub fn try_get_tree_expanded(
        &mut self,
        element: UiElementId,
        key: UiCollectionKey,
    ) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TryGetTreeExpanded(UiCommandTreeKey {
                command,
                element,
                key,
            }),
        )
    }

    pub fn try_set_tree_expanded(
        &mut self,
        element: UiElementId,
        key: UiCollectionKey,
        expanded: bool,
    ) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TrySetTreeExpanded(UiCommandTreeKeyFlag {
                command,
                element,
                key,
                expanded: expanded.into(),
            }),
        )
    }
}
