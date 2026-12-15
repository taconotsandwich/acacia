use acacia_ecs::World;
use acacia_ui_api::{UIDispatchOutcome, UIDispatchPhase, UIElementId, UIListenerCall};
use acacia_ui_mount::{UIDocumentStore, action_events::UIActionRecord, presentation::element_owner};

use crate::UIActionEvent;

/// The event visible to one synchronous listener.
pub struct UIEvent<'a> {
    action: UIActionEvent,
    passive: bool,
    outcome: &'a mut UIDispatchOutcome,
}

impl<'a> UIEvent<'a> {
    /// Construct an event for a delivery from the mounted dispatcher.
    pub fn new(world: &World, call: UIListenerCall<'_>, outcome: &'a mut UIDispatchOutcome) -> Option<Self> {
        let store = world.get_resource::<UIDocumentStore>()?;
        let canvas = element_owner(&store, call.action.source).ok()?;
        Some(Self {
            action: UIActionEvent::copied(
                &UIActionRecord {
                    canvas,
                    node: 0,
                    event: call.action,
                },
                call.arena,
            ),
            passive: call.options.passive.get(),
            outcome,
        })
    }

    /// The decoded action for this listener.
    pub fn action(&self) -> &UIActionEvent {
        &self.action
    }

    pub fn dispatch_phase(&self) -> UIDispatchPhase {
        self.action.dispatch_phase()
    }

    pub fn target(&self) -> UIElementId {
        self.action.action.origin
    }

    pub fn current_target(&self) -> UIElementId {
        self.action.source()
    }

    pub fn bubbles(&self) -> bool {
        let (event, phase) = self.action.what();
        event.bubbles(phase)
    }

    pub fn cancelable(&self) -> bool {
        self.action.cancelable()
    }

    pub fn default_prevented(&self) -> bool {
        self.outcome.default_prevented
    }

    /// Cancel the default if the event allows it and this listener is active.
    pub fn prevent_default(&mut self) {
        if !self.passive && self.cancelable() {
            self.outcome.default_prevented = true;
        }
    }

    /// Finish this node's listeners before stopping the path walk.
    pub fn stop_propagation(&mut self) {
        self.outcome.propagation_stopped = true;
    }

    /// Skip the remaining listeners on this node and along the path.
    pub fn stop_immediate_propagation(&mut self) {
        self.stop_propagation();
        self.outcome.immediate_propagation_stopped = true;
    }
}
