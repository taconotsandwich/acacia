//! Transition and animation events: who hears them before they reach the action stream.
//!
//! A movement is reported only from an element something listens to: the element
//! itself, an ancestor that asked for the event below any element that stops
//! propagation up, or a declarative audio cue on the element.
//! `UiPropertyBackend::publish_motion_events` filters tracks' edge events through
//! [`wanted_for_node`] so unlistening documents with no cues publish nothing.

use acacia_ui_api::{UiEventId, UiEventPhase};

use crate::dom::DomTree;
use crate::mounted::{MountedNode, node_audio_cue};

/// Whether anything hears `(event, phase)` from `node`: the node itself, or an
/// ancestor that asked for it with nothing between them ending its way up.
pub fn heard(dom: &DomTree, node: u32, event: UiEventId, phase: UiEventPhase) -> bool {
    let mut at = Some(node);
    while let Some(index) = at {
        let authored = &dom.nodes[index as usize];
        if authored.on_events.contains(event, phase) {
            return true;
        }
        if authored.stop_events.contains(event, phase) {
            return false;
        }
        at = authored.parent;
    }
    false
}

/// Whether `node` has any script/binding listener OR a declarative audio cue for `(event, phase)`.
pub(crate) fn wanted_for_node(
    dom: &DomTree,
    node: &MountedNode,
    idx: u32,
    event: UiEventId,
    phase: UiEventPhase,
) -> bool {
    heard(dom, idx, event, phase) || node_audio_cue(dom, node, idx, event, phase).is_some()
}
