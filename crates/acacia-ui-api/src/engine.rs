//! Engine-internal constructors and helpers that are not part of the script API.

use acacia_core::Entity;
use acacia_events::PropagationOutcome;

use crate::{UIDispatchPhase, UIEvent};
#[cfg(feature = "ecs")]
use crate::{UIListener, UIListenerCallback};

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
