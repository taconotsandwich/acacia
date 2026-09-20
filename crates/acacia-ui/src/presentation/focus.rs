//! Where keyboard focus is, and moving it.
//!
//! Focus is one seat per mounted document. Asking for it here is the same
//! change a click or a screen reader makes: the same reducer seats it, the same
//! blur/focus pair is published, and the same elements can hold it. There is no
//! way in here to focus something a person could not focus.
//!
//! What may hold focus is what the focus model says may hold it: an element the
//! author wrote focusable, one that named its place in the tab order, and every
//! enabled native control. Moving focus walks the same two orders the keys walk
//! -- the authored one and the laid-out one -- so a command and a key never
//! disagree about a document.

use acacia_core::Entity;
use acacia_ui_api::{UiActionModifiers, UiCommandError, UiElementId, UiFocusDirection};

use super::element_of;
use crate::action_stream::{UiActionSource, UiActionStream};
use crate::systems::{focus_step, focus_target, push_focus_change, seat_focus, UiFocusModality};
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
    crate::systems::style::settle_pending_styles(state);
    // The nearest element that can hold focus at or above the one named, which
    // is the same one a press there would focus, and nothing where there is
    // none: a plain element, a disabled control, one inside a hidden subtree.
    let target = focus_target(state.view(), node).ok_or(UiCommandError::PropertyNotWritable)?;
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
/// This is the move a key makes, asked for by name. `Next` and `Previous` walk
/// the authored order, with `tab-index` naming a place ahead of it and a
/// negative index out of it; the four directions walk the laid-out one, or
/// whatever `navigation-left` and its three siblings name instead. A modal
/// scope owns both, so a move never leaves an open dialog. Where the walk comes
/// back to the element that already holds focus -- a scope with one focusable
/// element in it -- that is no move, and nothing is published.
///
/// What a key would refuse and this does not is the key itself: an arrow
/// belongs to a focused text field before it belongs to focus navigation, and a
/// command naming a direction is nobody else's. Where focus may go is the
/// document's answer, and it is the same one either way.
pub fn move_presentation_focus(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: Entity,
    direction: UiFocusDirection,
) -> Option<UiElementId> {
    crate::systems::style::settle_pending_styles(state);
    let previous = state
        .focused_node
        .map(|node| UiActionSource::new(state, node));
    let target = crate::systems::collection_focus_step(state, direction)
        .unwrap_or_else(|| focus_step(state, direction))?;
    seat_focus(state, Some(target), UiFocusModality::Programmatic);
    let next = UiActionSource::new(state, target);
    let element = next.element;
    if previous.as_ref().map(|source| source.element) == Some(element) {
        return None;
    }
    push_focus_change(
        stream,
        canvas,
        state.target_window,
        UiActionModifiers::EMPTY,
        previous,
        Some(next),
    );
    Some(element)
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
