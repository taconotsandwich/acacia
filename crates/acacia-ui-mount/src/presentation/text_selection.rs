//! Where a text field's caret sits, what it has selected, and the verb that
//! puts text in the selection's place.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_text::{TextAffinity, TextFieldOp, TextFieldState, TextSelection};
use acacia_ui_api::{UIActionModifiers, UICommandError, UIElementId};

use super::element_of;
use crate::action_events::UIActionSink;
use crate::ecs_dom::UIWorldViews;
use crate::systems::controls::field_edit;
use crate::systems::controls::is_text_input;
use crate::systems::push_text_input;
use crate::{MountedUIInstance, UIActionSource};

pub fn presentation_text_selection(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
) -> Result<(usize, usize), UICommandError> {
    let node = element_of(world, state, element)?;
    let views = UIWorldViews::new(world);
    let tree = views.tree(state);
    if !is_text_input(tree, node) {
        return Err(UICommandError::WrongValueKind);
    }
    let value = tree.direct_text_content(node).unwrap_or_default();
    let selection = state
        .text_field(world, node)
        .as_deref()
        .map_or_else(TextSelection::default, TextFieldState::selection)
        .clamped(&value);
    Ok((selection.anchor(), selection.caret()))
}

pub fn set_presentation_text_selection(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: UIElementId,
    anchor: usize,
    focus: usize,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    let is_field = {
        let views = UIWorldViews::new(world);
        is_text_input(views.tree(state), node)
    };
    if !is_field {
        return Err(UICommandError::PropertyNotWritable);
    }
    let value = state.direct_text_content(world, node).unwrap_or_default();
    if !value.is_char_boundary(anchor) || !value.is_char_boundary(focus) {
        return Err(UICommandError::WrongValueKind);
    }
    let before = state
        .text_field(world, node)
        .as_deref()
        .map_or_else(TextSelection::default, TextFieldState::selection);
    for (offset, extend) in [(anchor, false), (focus, true)] {
        let op = TextFieldOp::Place {
            offset,
            affinity: TextAffinity::Downstream,
            extend,
        };
        field_edit::apply_op(world, state, node, op);
    }
    let after = state
        .text_field(world, node)
        .as_deref()
        .map_or_else(TextSelection::default, TextFieldState::selection);
    Ok(after != before)
}

pub fn try_presentation_replace_selection(
    world: &mut World,
    state: &mut MountedUIInstance,
    stream: Option<&mut UIActionSink<'_>>,
    canvas: Entity,
    element: UIElementId,
    text: &str,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    let is_field = {
        let views = UIWorldViews::new(world);
        is_text_input(views.tree(state), node)
    };
    if !is_field {
        return Err(UICommandError::PropertyNotWritable);
    }
    if state
        .text_field(world, node)
        .as_deref()
        .is_some_and(TextFieldState::is_composing)
    {
        return Ok(false);
    }
    let Some(value) = field_edit::apply_op(world, state, node, TextFieldOp::Commit(text)).value else {
        return Ok(false);
    };
    if let Some(stream) = stream {
        push_text_input(
            world,
            state,
            stream,
            canvas,
            UIActionSource::new(world, state, node),
            state.target_window,
            UIActionModifiers::EMPTY,
            &value,
        );
    }
    Ok(true)
}
