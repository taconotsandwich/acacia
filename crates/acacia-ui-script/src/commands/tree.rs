use super::UIPresentationCommands;
use acacia_ui_api::{
    UICollectionKey, UICommandId, UICommandTreeKey, UICommandTreeKeyFlag, UIElementId, UIPresentationCommandData,
};

impl UIPresentationCommands {
    pub fn try_get_tree_expanded(&mut self, element: UIElementId, key: UICollectionKey) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::TryGetTreeExpanded(UICommandTreeKey { command, element, key }),
        )
    }

    pub fn try_set_tree_expanded(&mut self, element: UIElementId, key: UICollectionKey, expanded: bool) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::TrySetTreeExpanded(UICommandTreeKeyFlag {
                command,
                element,
                key,
                expanded: expanded.into(),
            }),
        )
    }
}
