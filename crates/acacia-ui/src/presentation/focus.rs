//! Where keyboard focus is, and moving it.
//!
//! Focus is one seat per mounted document. Asking for it here is the same
//! change a click or a screen reader makes: the same reducer seats it, the same
//! blur/focus pair is published, and the same elements can hold it. There is no
//! way in here to focus something a person could not focus.
//!
//! What may hold focus is what the focus model says may hold it: an element the
//! author wrote focusable, one that named its place in the tab order, and every
//! enabled native control. Those are the elements this surface offers and the
//! ones sequential movement walks. Spatial movement here still reports that
//! focus did not move rather than guessing at one.

use acacia_core::Entity;
use acacia_ui_api::{UiActionModifiers, UiCommandError, UiElementId, UiFocusDirection};
use acacia_ui_style::Display;

use super::element_of;
use crate::action_stream::UiActionStream;
use crate::systems::controls::is_within_disabled_control;
use crate::systems::{
    focus_target, push_focus_change, seat_focus, UiActionSource, UiFocusModality,
};
use crate::MountedUiInstance;

/// Seat keyboard focus on the control `element` names, or on the control that
/// holds it when `element` names one of its parts.
///
/// Returns whether focus moved: asking for the focus an element already holds
/// changes nothing and publishes nothing. An element that cannot hold focus --
/// a plain element, a disabled control, one inside a hidden subtree -- refuses
/// the write, and focus stays where it was.
pub fn try_presentation_focus(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: Entity,
    element: UiElementId,
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    let target = focus_target(state.view(), node)
        .filter(|&target| can_hold_focus(state, target))
        .ok_or(UiCommandError::PropertyNotWritable)?;
    Ok(seat(state, stream, canvas, Some(target)))
}

/// Take keyboard focus off whatever holds it.
///
/// Returns whether focus moved; a document that had none is already clear.
pub fn clear_presentation_focus(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: Entity,
) -> bool {
    seat(state, stream, canvas, None)
}

/// Move focus one step in `direction`, reporting where it landed.
///
/// `Next` and `Previous` walk the elements that can hold focus in the order the
/// document was authored in and wrap around the ends, so a document with one
/// such element reports no move rather than refocusing it. The four spatial
/// directions have no order to walk yet and report no move.
pub fn move_presentation_focus(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: Entity,
    direction: UiFocusDirection,
) -> Option<UiElementId> {
    let forward = match direction {
        UiFocusDirection::Next => true,
        UiFocusDirection::Previous => false,
        UiFocusDirection::Left
        | UiFocusDirection::Right
        | UiFocusDirection::Up
        | UiFocusDirection::Down => return None,
    };
    let target = step(state, forward)?;
    seat(state, stream, canvas, Some(target));
    Some(state.identify(target))
}

/// Seat focus and publish the blur/focus pair the move produced.
fn seat(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: Entity,
    target: Option<u32>,
) -> bool {
    let Some(previous) = seat_focus(state, target, UiFocusModality::Programmatic) else {
        return false;
    };
    let window = state.target_window;
    push_focus_change(
        stream,
        canvas,
        window,
        UiActionModifiers::EMPTY,
        previous.map(|node| UiActionSource::new(state, node)),
        target.map(|node| UiActionSource::new(state, node)),
    );
    true
}

/// Whether `node` is itself an element that can hold focus right now.
///
/// `focus_target` answers with the control an interaction at `node` focuses, so
/// a node that is its own focus target is one of the elements the focus order
/// is made of. A control the author disabled is not one, and neither is one
/// nothing draws: the runtime visibility gate and an authored `display: none`
/// both resolve to no box, on the element or on anything above it.
fn can_hold_focus(state: &MountedUiInstance, node: u32) -> bool {
    if focus_target(state.view(), node) != Some(node)
        || is_within_disabled_control(state.view(), node)
    {
        return false;
    }
    let mut current = Some(node);
    while let Some(idx) = current {
        if state.style(idx).display == Display::None {
            return false;
        }
        current = state.view().parent(idx);
    }
    true
}

/// The element focus moves to from where it is now, or nothing when there is
/// nowhere else to go.
fn step(state: &MountedUiInstance, forward: bool) -> Option<u32> {
    let order = focus_order(state);
    if order.is_empty() {
        return None;
    }
    let next = match state.focused_node.and_then(|node| {
        order
            .iter()
            .position(|&candidate| candidate == node)
            .map(|at| {
                if forward {
                    (at + 1) % order.len()
                } else {
                    (at + order.len() - 1) % order.len()
                }
            })
    }) {
        Some(at) => order[at],
        // Focus that is nowhere, or on an element that has since left the
        // order, enters at the end the direction comes from.
        None if forward => order[0],
        None => order[order.len() - 1],
    };
    (state.focused_node != Some(next)).then_some(next)
}

/// The elements that can hold focus, in the order the document was authored in.
fn focus_order(state: &MountedUiInstance) -> Vec<u32> {
    let mut order = Vec::new();
    let mut stack = vec![state.root()];
    while let Some(node) = stack.pop() {
        if can_hold_focus(state, node) {
            order.push(node);
        }
        // Children are held in source order, so pushing them backwards leaves
        // the first one on top and the walk in document order.
        stack.extend(state.view().children(node).iter().rev().copied());
    }
    order
}
