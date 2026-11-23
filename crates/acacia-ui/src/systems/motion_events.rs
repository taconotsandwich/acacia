//! Transition and animation events: who hears them, and how they reach the
//! action stream.
//!
//! A movement is reported only from an element something listens to, the
//! element itself or an ancestor that asked for the event below any element
//! that ends its way up. Who listens is asked only on a frame a movement
//! crosses an edge, with one walk up the element's ancestors; every other
//! frame costs the one comparison that says no edge was crossed, and a
//! document that listens to nothing publishes nothing.
//!
//! What a frame owes is queued on the instance and published by the animation
//! and transition passes. The restyle that cancels a movement runs before
//! them and has no stream of its own, and the queue keeps the element each
//! record is addressed to as it was when the movement stopped.

use acacia_core::Entity;
use acacia_ui_api::{UiActionModifiers, UiActionPayloadData, UiEventId, UiEventKey};

use crate::action_stream::{UiActionSource, UiActionStream};
use crate::dom::DomTree;
use crate::mounted::MountedUiInstance;

/// Whether anything hears `event` from `node`: the node itself, or an ancestor
/// that asked for it with nothing between them ending its way up.
pub(crate) fn heard(dom: &DomTree, node: u32, event: UiEventId) -> bool {
    let bit = event.bit();
    let mut at = Some(node);
    while let Some(index) = at {
        let authored = &dom.nodes[index as usize];
        if authored.on_events & bit != 0 {
            return true;
        }
        if authored.stop_events & bit != 0 {
            return false;
        }
        at = authored.parent;
    }
    false
}

/// Queue `key` from `node` for the canvas's next publish.
pub(crate) fn owe(state: &mut MountedUiInstance, node: u32, key: UiEventKey) {
    let source = UiActionSource::new(state, node);
    state.motion_events.push((source, key));
}

/// Publish every movement event `state` owes, in the order they were owed.
pub(crate) fn publish(
    state: &mut MountedUiInstance,
    mut stream: Option<&mut UiActionStream>,
    canvas: Entity,
) {
    let window = state.target_window;
    for (source, key) in state.motion_events.drain(..) {
        super::push_ui_event(
            stream.as_deref_mut(),
            canvas,
            source,
            window,
            key,
            UiActionModifiers::EMPTY,
            UiActionPayloadData::None,
        );
    }
}
