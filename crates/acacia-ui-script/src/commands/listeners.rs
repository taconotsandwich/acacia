use acacia_core::Entity;
use acacia_events::entity_to_u64;
use acacia_ui_api::{UICommandId, UICommandListenerId, UIListenerId, UIPresentationCommandData};

use super::UIPresentationCommands;

impl UIPresentationCommands {
    /// Remove the listener `listener` from `element`.
    pub fn remove_event_listener(&mut self, element: Entity, listener: UIListenerId) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::RemoveEventListener(UICommandListenerId {
                command,
                element: entity_to_u64(element),
                listener,
            }),
        )
    }
}
