use acacia_ui_api::{
    UiCommandId, UiCommandListener, UiCommandListenerId, UiElementId, UiEventId, UiEventPhase, UiListenerHostKind,
    UiListenerId, UiListenerOptions, UiPresentationCommandData,
};

use super::UiPresentationCommands;

impl UiPresentationCommands {
    /// Register a callable owned by a language host. The engine mints and
    /// returns its generational `UiListenerId` in the command result.
    pub fn add_event_listener(
        &mut self,
        element: UiElementId,
        event_id: UiEventId,
        phase: UiEventPhase,
        options: UiListenerOptions,
        host: UiListenerHostKind,
    ) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::AddEventListener(UiCommandListener {
                command,
                element,
                listener: UiListenerId::default(),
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
        element: UiElementId,
        host: UiListenerHostKind,
        listener: UiListenerId,
    ) -> UiCommandId {
        let command = self.claim();
        self.push(
            command,
            UiPresentationCommandData::RemoveEventListener(UiCommandListenerId {
                command,
                element,
                listener,
                host,
            }),
        )
    }
}
