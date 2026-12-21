use acacia_core::Entity;
use acacia_events::entity_to_u64;
use acacia_ui_api::*;

use super::UIPresentationCommands;
impl UIPresentationCommands {
    pub fn document_instance(&mut self, canvas: u64) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::TryGetDocumentInstance(UICommandCanvas { command, canvas }),
        )
    }
    pub fn find_element(&mut self, document_instance: UIDocumentInstanceId, authored_id: &str) -> UICommandId {
        let command = self.claim();
        let authored_id = self.arena.push_str(authored_id);
        self.push(
            command,
            UIPresentationCommandData::TryFindElement(UICommandFindElement {
                command,
                document_instance,
                authored_id,
            }),
        )
    }
    /// Every authored element of the document `selector` matches, answered
    /// in document order.
    pub fn find_all(&mut self, document_instance: UIDocumentInstanceId, selector: &str) -> UICommandId {
        let command = self.claim();
        let selector = self.arena.push_str(selector);
        self.push(
            command,
            UIPresentationCommandData::FindAll(UICommandFindAll {
                command,
                document_instance,
                selector,
            }),
        )
    }
    pub fn find_collection_item(&mut self, view: Entity, key: UICollectionKey, authored_id: &str) -> UICommandId {
        let command = self.claim();
        let authored_id = self.arena.push_str(authored_id);
        self.push(
            command,
            UIPresentationCommandData::TryFindCollectionItem(UICommandFindItem {
                command,
                view: entity_to_u64(view),
                key,
                authored_id,
            }),
        )
    }
    pub fn collection_count(
        &mut self,
        document_instance: UIDocumentInstanceId,
        collection: UICollectionId,
    ) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::TryGetCollectionCount(UICommandCollection {
                command,
                document_instance,
                collection,
            }),
        )
    }
    pub fn resolve_state(&mut self, name: &str) -> UICommandId {
        let command = self.claim();
        let name = self.arena.push_str(name);
        self.push(
            command,
            UIPresentationCommandData::ResolveState(UICommandStateName { command, name }),
        )
    }
}
