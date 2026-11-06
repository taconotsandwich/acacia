//! Opening and closing popups from the presentation surface.
//!
//! A command opens the same popup a gesture opens, through the same manager: it
//! is placed by what the document says about it, it owns what that says it owns,
//! and it is dismissed by the same presses and keys. What a command adds is the
//! two things a gesture cannot say -- which popup, and against what -- so an
//! anchor given here stands in for the authored one and nothing else changes.
//!
//! Closing takes the popups the closing popup opened with it. A menu raised
//! from inside a dialog cannot outlive the dialog: it would stand over nothing,
//! anchored to a box that is back in its author's flow.

use acacia_core::Entity;
use acacia_ui_api::{UiActionModifiers, UiCommandError, UiElementId, UiPopupCloseReason};

use super::element_of;
use crate::MountedUiInstance;
use crate::action_stream::UiActionStream;
use crate::popup::UiPopupAnchor;
use crate::systems::popup::{PopupOpening, close, open_as};

/// Open the popup `element` names, against `anchor` where one is given.
///
/// Returns whether anything changed: opening a popup that is already open
/// against the same anchor is not opening it again, and does not disturb what
/// is over it.
pub fn try_presentation_open_popup(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: Entity,
    element: UiElementId,
    anchor: Option<UiElementId>,
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    let node = crate::systems::controls::select::popup(state.view(), node).unwrap_or(node);
    let mut opening =
        PopupOpening::authored(state, node, acacia_ui_api::UiPopupOpenReason::Programmatic);
    if let Some(anchor) = anchor {
        let anchor = element_of(state, anchor)?;
        opening.anchor = UiPopupAnchor::Element(anchor);
        opening.within = Some(anchor);
    }
    Ok(open_as(
        state,
        stream,
        canvas,
        node,
        opening,
        UiActionModifiers::default(),
    ))
}

/// Close the popup `element` names, and everything it opened.
///
/// Returns whether anything closed: closing a popup that is not open changes
/// nothing and is not a refusal, because the caller asked for a state the
/// document is already in.
pub fn try_presentation_close_popup(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: Entity,
    element: UiElementId,
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    let node = crate::systems::controls::select::popup(state.view(), node).unwrap_or(node);
    Ok(close(
        state,
        stream,
        canvas,
        node,
        UiPopupCloseReason::Programmatic,
        UiActionModifiers::default(),
    ))
}
