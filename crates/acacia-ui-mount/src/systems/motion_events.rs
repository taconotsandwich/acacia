//! Transition and animation events: who hears them before they reach the action stream.
//!
//! A movement is reported only from an element something listens to: the element
//! itself, an ancestor that asked for the event below any element that stops
//! propagation up, or a declarative audio cue on the element.
//! `UiPropertyBackend::publish_motion_events` filters tracks' edge events through
//! [`wanted_for_node`] so unlistening documents with no cues publish nothing.

use acacia_ui_api::UiEventId;

use crate::dom::DomTree;
use crate::mounted::{MountedNode, node_has_audio_cue_for_event};

/// Whether anything hears `event` from `node`: the node itself, or an ancestor
/// that asked for it with nothing between them ending its way up.
pub fn heard(dom: &DomTree, node: u32, event: UiEventId) -> bool {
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

/// Whether `node` has any script/binding listener OR a declarative audio cue for `event`.
pub(crate) fn wanted_for_node(dom: &DomTree, node: &MountedNode, idx: u32, event: UiEventId) -> bool {
    heard(dom, idx, event) || node_has_audio_cue_for_event(dom, node, idx, event)
}
