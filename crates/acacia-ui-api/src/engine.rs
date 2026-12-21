//! Engine-internal constructors and helpers that are not part of the script API.

use acacia_core::Entity;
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

/// Construct a trusted DOM [`UIEvent`] from an internal UI action event.
#[allow(clippy::too_many_arguments)]
pub fn event_from_action(
    canvas: Entity,
    frame: u64,
    sequence: u64,
    window: u64,
    target: Entity,
    current_target: Entity,
    dispatch_phase: UIDispatchPhase,
    key: UIEventKey,
    modifiers: UIActionModifiers,
    authored_id: String,
    collection_view: Option<Entity>,
    collection_key: Option<UICollectionKey>,
    payload: &UIActionPayloadData,
) -> Option<UIEvent> {
    UIEvent::from_action(
        canvas,
        frame,
        sequence,
        window,
        target,
        current_target,
        dispatch_phase,
        key,
        modifiers,
        authored_id,
        collection_view,
        collection_key,
        payload,
    )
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

/// Prepare a synthetic [`UIEvent`] for one listener delivery during DOM dispatch.
#[allow(clippy::too_many_arguments)]
pub fn prepare_synthetic_event(
    event: &mut UIEvent,
    canvas: Entity,
    target: Entity,
    current_target: Entity,
    window: u64,
    authored_id: String,
    dispatch_phase: UIDispatchPhase,
    passive: bool,
    outcome: PropagationOutcome,
) {
    event.prepare_synthetic(
        canvas,
        target,
        current_target,
        window,
        authored_id,
        dispatch_phase,
        passive,
        outcome,
    );
}
