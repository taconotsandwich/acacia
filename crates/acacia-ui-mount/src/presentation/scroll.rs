//! Bringing an element into view from outside the frame.
//!
//! The move is the move a wheel makes: the same offsets, clamped by the same
//! room, and the same scroll actions published to the same stream, so a
//! consumer reading actions cannot tell a scroll asked for here from one a
//! person turned a wheel for.
//!
//! What is asked for is where the element should come to rest, not how far
//! anything should move. An element that is already shown under the alignment
//! it was asked for reports that nothing moved, which is an answer rather than
//! a refusal -- and so is an element inside nothing that scrolls, or one no
//! layout has placed. Only a handle that names no element here is refused.

use acacia_core::Entity;
use acacia_ui_api::{UiActionModifiers, UiCommandError, UiElementId, UiScrollAlignment};

use super::element_of;
use crate::MountedUIInstance;
use crate::action_events::UIActionSink;
use crate::systems::push_scroll;

/// Set a container's offset, clamped to its scrollable extent, without changing focus.
pub fn try_presentation_set_scroll_offset(
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: UiElementId,
    offset: [f32; 2],
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    if !offset.iter().all(|value| value.is_finite()) {
        return Err(UiCommandError::WrongValueKind);
    }
    let intent = crate::systems::scroll::snap::SnapIntent::ReSnap;
    let Some(advance) = crate::systems::scroll::navigate_scroll(state, node, offset, intent) else {
        return Ok(false);
    };
    if let crate::systems::scroll::ScrollAdvance::Moved(delta) = advance {
        let window = state.target_window;
        push_scroll(stream, canvas, state, node, window, UiActionModifiers::EMPTY, delta);
    }
    Ok(true)
}

/// Scroll every box between `element` and the root until it is shown, with
/// `block` deciding where it rests down the page and `inline` across it.
///
/// Returns whether anything moved.
pub fn try_presentation_scroll_into_view(
    state: &mut MountedUIInstance,
    mut stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: UiElementId,
    block: UiScrollAlignment,
    inline: UiScrollAlignment,
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    let window = state.target_window;
    let (moved, any_changed) = crate::systems::scroll::into_view(state, node, block, inline);
    for &(node, delta) in &moved {
        push_scroll(
            stream.as_deref_mut(),
            canvas,
            state,
            node,
            window,
            UiActionModifiers::EMPTY,
            delta,
        );
    }
    Ok(any_changed)
}
