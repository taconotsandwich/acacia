use acacia_ui_api::{UICommandId, UICommandListenerId, UIElementId, UIListenerId, UIPresentationCommandData};

use super::UIPresentationCommands;

impl UIPresentationCommands {
    /// Remove the listener `listener` from `element`.
    pub fn remove_event_listener(&mut self, element: UIElementId, listener: UIListenerId) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::RemoveEventListener(UICommandListenerId {
                command,
                element,
                listener,
            }),
        )
    }
}
