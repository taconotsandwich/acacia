use super::UiPresentationCommands;
use acacia_ui_api::*;
impl UiPresentationCommands {
    pub fn document_instance(&mut self, canvas: u64) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TryGetDocumentInstance(UiCommandCanvas { command, canvas }),
        )
    }
    pub fn find_element(
        &mut self,
        document_instance: UiDocumentInstanceId,
        authored_id: &str,
    ) -> UiCommandId {
        let command = self.claim();
        let authored_id = self.arena.push_str(authored_id);
        self.push(
            command,
            UiPresentationCommandData::TryFindElement(UiCommandFindElement {
                command,
                document_instance,
                authored_id,
            }),
        )
    }
    /// Every authored element of the document `selector` matches, answered
    /// in document order.
    pub fn find_all(
        &mut self,
        document_instance: UiDocumentInstanceId,
        selector: &str,
    ) -> UiCommandId {
        let command = self.claim();
        let selector = self.arena.push_str(selector);
        self.push(
            command,
            UiPresentationCommandData::FindAll(UiCommandFindAll {
                command,
                document_instance,
                selector,
            }),
        )
    }
    pub fn find_collection_item(
        &mut self,
        view: UiElementId,
        key: UiCollectionKey,
        authored_id: &str,
    ) -> UiCommandId {
        let command = self.claim();
        let authored_id = self.arena.push_str(authored_id);
        self.push(
            command,
            UiPresentationCommandData::TryFindCollectionItem(UiCommandFindItem {
                command,
                view,
                key,
                authored_id,
            }),
        )
    }
    pub fn collection_count(
        &mut self,
        document_instance: UiDocumentInstanceId,
        collection: UiCollectionId,
    ) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::TryGetCollectionCount(UiCommandCollection {
                command,
                document_instance,
                collection,
            }),
        )
    }
    pub fn resolve_state(&mut self, name: &str) -> UiCommandId {
        let command = self.claim();
        let name = self.arena.push_str(name);
        self.push(
            command,
            UiPresentationCommandData::ResolveState(UiCommandStateName { command, name }),
        )
    }
    pub fn style_value(
        &mut self,
        build: impl FnOnce(&mut crate::script::UiMessageArena) -> UiPropertyValue,
    ) -> UiPropertyValue {
        build(&mut self.arena)
    }
}
