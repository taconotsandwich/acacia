//! Engine-internal constructors and helpers that are not part of the script API.

use acacia_core::{Entity, WindowId};
use acacia_events::PropagationOutcome;

use crate::{
    UIActionModifiers, UIActionPayloadData, UICollectionKey, UIDispatchPhase, UIEvent, UIEventKey, UIListenerId,
};
#[cfg(feature = "ecs")]
use crate::{UIDispatchOutcome, UIListener, UIListenerCall, UIListenerCallback};

/// Wrap a [`UIListenerCallback`] as a script-facing [`UIListener`].
#[cfg(feature = "ecs")]
pub fn ui_listener(callback: std::sync::Arc<dyn UIListenerCallback>) -> UIListener {
    UIListener { inner: callback }
}

/// Extract the underlying [`UIListenerCallback`] from a [`UIListener`].
#[cfg(feature = "ecs")]
pub fn ui_listener_callback(listener: UIListener) -> std::sync::Arc<dyn UIListenerCallback> {
    listener.inner
}

/// Construct a [`UIListenerId`] from a raw engine slot id.
pub const fn ui_listener_id(value: u64) -> UIListenerId {
    UIListenerId::new(value)
}

/// Arguments for constructing a trusted DOM [`UIEvent`] from an internal UI action event.
#[derive(Clone, Debug)]
pub struct UIActionEventInit<'a> {
    pub canvas: Entity,
    pub frame: u64,
    pub sequence: u64,
    pub window: WindowId,
    pub target: Entity,
    pub current_target: Entity,
    pub dispatch_phase: UIDispatchPhase,
    pub key: UIEventKey,
    pub modifiers: UIActionModifiers,
    pub authored_id: String,
    pub collection_view: Option<Entity>,
    pub collection_key: Option<UICollectionKey>,
    pub payload: &'a UIActionPayloadData,
}

/// Construct a trusted DOM [`UIEvent`] from an internal UI action event.
pub fn event_from_action(init: UIActionEventInit<'_>) -> Option<UIEvent> {
    UIEvent::from_action(init)
}

/// Canvas entity that produced `event`.
pub const fn event_canvas(event: &UIEvent) -> Entity {
    event.canvas
}

/// Monotonic queue sequence number for `event`, or zero during synchronous
/// listener dispatch.
pub const fn event_sequence(event: &UIEvent) -> u64 {
    event.sequence
}

/// Attach synchronous dispatch flags before invoking a listener.
pub const fn event_with_dispatch_state(mut event: UIEvent, passive: bool, outcome: PropagationOutcome) -> UIEvent {
    event.passive = passive;
    event.outcome = outcome;
    event
}

/// Current propagation outcome after listener execution.
pub const fn event_propagation_outcome(event: &UIEvent) -> PropagationOutcome {
    event.outcome
}

/// Prepare a synchronous listener delivery event with its passive flag and
/// current dispatch outcome.
#[cfg(feature = "ecs")]
pub fn event_for_listener_call(call: &UIListenerCall<'_>, outcome: &UIDispatchOutcome) -> UIEvent {
    event_with_dispatch_state(
        call.event.clone(),
        call.options.passive,
        PropagationOutcome {
            default_prevented: outcome.default_prevented,
            propagation_stopped: outcome.propagation_stopped,
            immediate_propagation_stopped: outcome.immediate_propagation_stopped,
        },
    )
}

/// Write back any propagation or default-prevention flags set during a
/// synchronous listener callback.
#[cfg(feature = "ecs")]
pub fn write_event_dispatch_outcome(event: &UIEvent, outcome: &mut UIDispatchOutcome) {
    outcome.default_prevented |= event.outcome.default_prevented;
    outcome.propagation_stopped |= event.outcome.propagation_stopped;
    outcome.immediate_propagation_stopped |= event.outcome.immediate_propagation_stopped;
}

/// Arguments for preparing a synthetic [`UIEvent`] for one listener delivery during DOM dispatch.
#[derive(Clone, Debug)]
pub struct UISyntheticEventInit {
    pub canvas: Entity,
    pub target: Entity,
    pub current_target: Entity,
    pub window: WindowId,
    pub authored_id: String,
    pub dispatch_phase: UIDispatchPhase,
    pub passive: bool,
    pub outcome: PropagationOutcome,
}

/// Prepare a synthetic [`UIEvent`] for one listener delivery during DOM dispatch.
pub fn prepare_synthetic_event(event: &mut UIEvent, init: UISyntheticEventInit) {
    event.prepare_synthetic(init);
}
