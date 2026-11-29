//! Where a text field's caret sits, what it has selected, and the verb that
//! puts text in the selection's place.
//!
//! A selection is two byte offsets into the value the field holds: the anchor,
//! where it was started, and the focus, where the caret is. A range dragged
//! leftwards ends before it starts, and a caret is a selection whose two ends
//! meet. Writing one moves the caret the way a pointer does, so what a script
//! selects is published as a selection change on the same stream a person's
//! selection is.

use acacia_core::Entity;
use acacia_ui_api::{UiActionModifiers, UiCommandError, UiElementId};
use acacia_ui_text::{TextAffinity, TextFieldOp, TextFieldState, TextSelection};

use super::element_of;
use crate::action_stream::UiActionStream;
use crate::systems::controls::field_edit;
use crate::systems::controls::is_text_input;
use crate::systems::push_text_changed;
use crate::{MountedUiInstance, UiActionSource};

/// The anchor and the focus of a text field's selection.
///
/// A field nothing has edited holds a caret at the start. Only a field holds a
/// selection, so any other element is refused as the wrong kind.
pub fn presentation_text_selection(
    state: &MountedUiInstance,
    element: UiElementId,
) -> Result<(usize, usize), UiCommandError> {
    let node = element_of(state, element)?;
    if !is_text_input(state.view(), node) {
        return Err(UiCommandError::WrongValueKind);
    }
    let value = state.direct_text_content(node).unwrap_or_default();
    // A value written since the selection was made can be shorter than it.
    let selection = state
        .text_field(node)
        .map_or_else(TextSelection::default, TextFieldState::selection)
        .clamped(&value);
    Ok((selection.anchor(), selection.caret()))
}

/// Select from `anchor` to `focus` in a text field, reporting whether the
/// selection moved.
///
/// Both ends must lie on character boundaries of the value; an end inside a
/// cluster of characters drawn as one moves to the cluster's start, as the
/// caret a pointer seats does. The selection is shown while the field has
/// focus. A field an input method is composing into belongs to the
/// composition, so nothing moves until it ends.
pub fn set_presentation_text_selection(
    state: &mut MountedUiInstance,
    element: UiElementId,
    anchor: usize,
    focus: usize,
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    if !is_text_input(state.view(), node) {
        return Err(UiCommandError::PropertyNotWritable);
    }
    let value = state.direct_text_content(node).unwrap_or_default();
    if !value.is_char_boundary(anchor) || !value.is_char_boundary(focus) {
        return Err(UiCommandError::WrongValueKind);
    }
    let selection = |state: &MountedUiInstance| {
        state
            .text_field(node)
            .map_or_else(TextSelection::default, TextFieldState::selection)
    };
    // Seating the anchor collapses the selection on the way, so only where
    // it ends says whether it moved.
    let before = selection(state);
    for (offset, extend) in [(anchor, false), (focus, true)] {
        let op = TextFieldOp::Place {
            offset,
            affinity: TextAffinity::Downstream,
            extend,
        };
        field_edit::apply_op(state, node, op);
    }
    Ok(selection(state) != before)
}

/// Put `text` in place of what a text field has selected, as if it were typed
/// there, reporting whether the value changed.
///
/// The field's own rules hold: a read-only field takes nothing, a single line
/// takes no line breaks, and a filter refuses a value it does not accept. A
/// change is published as the text change typing publishes. A field an input
/// method is composing into is left to the composition.
pub fn try_presentation_replace_selection(
    state: &mut MountedUiInstance,
    stream: Option<&mut UiActionStream>,
    canvas: Entity,
    element: UiElementId,
    text: &str,
) -> Result<bool, UiCommandError> {
    let node = element_of(state, element)?;
    if !is_text_input(state.view(), node) {
        return Err(UiCommandError::PropertyNotWritable);
    }
    if state
        .text_field(node)
        .is_some_and(TextFieldState::is_composing)
    {
        return Ok(false);
    }
    let Some(value) = field_edit::apply_op(state, node, TextFieldOp::Commit(text)).value else {
        return Ok(false);
    };
    if let Some(stream) = stream {
        push_text_changed(
            stream,
            canvas,
            UiActionSource::new(state, node),
            state.target_window,
            UiActionModifiers::EMPTY,
            &value,
        );
    }
    Ok(true)
}
