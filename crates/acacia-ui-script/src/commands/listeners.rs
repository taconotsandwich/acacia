use acacia_ui_api::{
    UICommandId, UICommandListener, UICommandListenerId, UIElementId, UIEventId, UIEventPhase, UIListenerHostKind,
    UIListenerId, UIListenerOptions, UIPresentationCommandData,
};

use super::UIPresentationCommands;

impl UIPresentationCommands {
    /// Register a callable owned by a language host. The engine mints and
    /// returns its generational `UIListenerId` in the command result.
    pub fn add_event_listener(
        &mut self,
        element: UIElementId,
        event_id: UIEventId,
        phase: UIEventPhase,
        options: UIListenerOptions,
        host: UIListenerHostKind,
    ) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::AddEventListener(UICommandListener {
                command,
                element,
                listener: UIListenerId::default(),
                event: event_id,
                phase,
                host,
                options,
            }),
        )
    }

    /// Remove a registration by its host-owned identity.
    pub fn remove_event_listener(
        &mut self,
        element: UIElementId,
        host: UIListenerHostKind,
        listener: UIListenerId,
    ) -> UICommandId {
        let command = self.claim();
        self.push(
            command,
            UIPresentationCommandData::RemoveEventListener(UICommandListenerId {
                command,
                element,
                listener,
                host,
            }),
        )
    }
}
