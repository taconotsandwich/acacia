//! Transition and animation events: who hears them before they reach dispatch.
//!
//! A movement is reported only from an element something listens to: a code
//! listener registered on the element itself, a capturing ancestor, or a
//! bubbling ancestor when the event bubbles.
//! `UIPropertyBackend::publish_motion_events` filters tracks' edge events
//! through [`heard`] so unlistening documents publish nothing.

use acacia_ui_api::{UIEventId, UIEventPhase};

use crate::MountedUIInstance;

/// Whether any code listener hears `(event_id, phase)` from `node`: a
/// capturing ancestor, the node itself, or a bubbling ancestor when the event
/// bubbles.
pub fn heard(instance: &MountedUIInstance, node: u32, event_id: UIEventId, phase: UIEventPhase) -> bool {
    instance.has_code_listener_on_node(node, event_id.at(phase), false)
}
