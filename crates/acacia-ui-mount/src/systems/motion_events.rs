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

/// Whether anything hears `(event_id, phase)` from `node`: a capturing ancestor
/// above any ancestor that stops capture, the node itself, or a bubbling
/// ancestor when the event bubbles and nothing between them stops propagation.
pub fn heard(dom: &DomTree, node: u32, event_id: UiEventId, phase: UiEventPhase) -> bool {
    if dom.any_capture_events.contains(event_id, phase) || dom.any_capture_stop_events.contains(event_id, phase) {
        let mut ancestors = Vec::new();
        let mut parent = dom.nodes[node as usize].parent;
        while let Some(index) = parent {
            let authored = &dom.nodes[index as usize];
            if !authored.is_select_picker {
                ancestors.push(index);
            }
            parent = authored.parent;
        }
        for &index in ancestors.iter().rev() {
            let authored = &dom.nodes[index as usize];
            if authored.capture_events.contains(event_id, phase) {
                return true;
            }
            if authored.capture_stop_events.contains(event_id, phase) {
                return false;
            }
        }
    }
    let target = &dom.nodes[node as usize];
    if target.on_events.contains(event_id, phase) {
        return true;
    }
    if target.stop_events.contains(event_id, phase) || !event_id.bubbles(phase) {
        return false;
    }
    let mut at = target.parent;
    while let Some(index) = at {
        let authored = &dom.nodes[index as usize];
        if !authored.is_select_picker {
            if authored.on_events.contains(event_id, phase) {
                return true;
            }
            if authored.stop_events.contains(event_id, phase) {
                return false;
            }
        }
        at = authored.parent;
    }
    false
}

/// Whether `node` has any script/binding listener OR a declarative audio cue for `(event_id, phase)`.
pub(crate) fn wanted_for_node(
    dom: &DomTree,
    node: &MountedNode,
    idx: u32,
    event_id: UiEventId,
    phase: UiEventPhase,
) -> bool {
    heard(dom, idx, event_id, phase) || node_audio_cue(node, event_id, phase).is_some()
}
