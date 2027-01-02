//! The typed presentation surface of one mounted instance.

pub mod binding;
pub mod check;
pub mod collection;
mod collection_focus;
use acacia_core::engine::EntityBits;
pub use collection_focus::try_presentation_collection_focus;
mod draw;
pub use draw::{DRAW_ELEMENT, UIDrawItem, presentation_draw_list, replace_presentation_draw_list};
pub use draw::{DrawList, DrawShapes};
mod focus;
mod geometry;
mod popup;
mod scroll;
mod selection;
mod text_ranges;
mod text_selection;
mod text_utf16;
mod tree;
mod value;
mod value_number;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{UIActionId, UICommandError, UIStateId};

use crate::components::{UIElement, UIHandleRefusal, UIText};
use crate::ecs_dom::{UITreeView, UIWorldViews};
use crate::systems::controls::is_text_input;
use crate::{MountedUIInstance, UIDocumentStore};

pub use binding::{
    UIBindingValue, UIBindingWrite, apply_presentation_bindings, presentation_binding, set_presentation_binding,
};
pub use collection::{apply_presentation_collection_diff, presentation_collection, replace_presentation_collection};
pub use focus::{FocusPath, focus_paths};
pub use focus::{clear_presentation_focus, move_presentation_focus, presentation_focus_within, try_presentation_focus};
pub use geometry::{
    UIElementPlacement, UIPlacementMark, presentation_element_rect, presentation_hit_test_window,
    presentation_placement_mark, presentation_placements,
};
pub(crate) use geometry::{dom_rect, node_scroll_offset};
pub use popup::{try_presentation_close_popup, try_presentation_open_modal, try_presentation_open_popup};
pub use scroll::{try_presentation_scroll_into_view, try_presentation_set_scroll_offset};
pub use selection::{
    presentation_selected_index, presentation_selected_key, presentation_selected_keys,
    set_presentation_selected_index, set_presentation_selected_key, set_presentation_selected_keys,
};
pub use text_ranges::set_presentation_text_ranges;
pub use text_selection::{
    presentation_text_selection, set_presentation_text_selection, try_presentation_replace_selection,
};
pub use text_utf16::{
    presentation_text_selection_utf16, set_presentation_text_ranges_utf16, set_presentation_text_selection_utf16,
};
pub use tree::{presentation_tree_expanded, set_presentation_tree_expanded};
pub use value::{
    presentation_checked, presentation_enabled, presentation_hidden, presentation_number, set_presentation_checked,
    set_presentation_enabled, set_presentation_hidden, set_presentation_number,
};
pub use value_number::{presentation_value_as_number, set_presentation_value_as_number};

impl From<UIHandleRefusal> for UICommandError {
    fn from(refusal: UIHandleRefusal) -> Self {
        match refusal {
            UIHandleRefusal::Stale => Self::StaleGeneration,
            UIHandleRefusal::ForeignInstance => Self::UnknownElement,
            UIHandleRefusal::NotWritableText => Self::TopologyMutation,
            UIHandleRefusal::NotALonghand => Self::PropertyNotWritable,
            UIHandleRefusal::UnsupportedValue => Self::WrongValueKind,
        }
    }
}

/// The canvas whose mount answers for `element`.
pub fn element_owner(world: &World, store: &UIDocumentStore, element: Entity) -> Result<Entity, UICommandError> {
    if element == Entity::PLACEHOLDER {
        return Err(UICommandError::UnknownElement);
    }
    if world.is_alive(element) {
        let canvas = world
            .get::<UIElement>(element)
            .map(|el| el.canvas)
            .or_else(|| world.get::<UIText>(element).map(|text| text.canvas));
        if let Some(canvas) = canvas
            && store.contains(canvas)
        {
            return Ok(canvas);
        }
        return Err(UICommandError::UnknownElement);
    }
    if world.is_stale_entity(element) {
        return Err(UICommandError::StaleGeneration);
    }
    Err(UICommandError::UnknownElement)
}

/// The entity `element` names on this instance, or why it names none.
pub fn element_of(world: &World, state: &MountedUIInstance, element: Entity) -> Result<Entity, UICommandError> {
    state.resolve(world, element).map_err(Into::into)
}

/// The text field `element` names, or why its value takes no selection and no
/// ranges.
fn writable_text_field(world: &World, state: &MountedUIInstance, element: Entity) -> Result<Entity, UICommandError> {
    let node = element_of(world, state, element)?;
    let views = UIWorldViews::new(world);
    if is_text_input(views.tree(state), node) {
        Ok(node)
    } else {
        Err(UICommandError::PropertyNotWritable)
    }
}

/// The text of an element's writable text slot.
pub fn presentation_text(world: &World, state: &MountedUIInstance, element: Entity) -> Result<String, UICommandError> {
    let node = element_of(world, state, element)?;
    if state.text_slot_of(node).is_none() {
        return Err(UICommandError::WrongValueKind);
    }
    Ok(state.direct_text_content(world, node).unwrap_or_default())
}

/// Replace the text of an element's writable text slot.
pub fn set_presentation_text(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    value: &str,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    let changed = state
        .write_text_slot(world, node, value)
        .map_err(UICommandError::from)?;
    crate::systems::controls::field_edit::sync_committed_baseline(world, state, node);
    Ok(changed)
}

/// Add or remove one class on an element.
pub fn set_presentation_class(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    class_name: &str,
    enabled: bool,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    Ok(state.write_class_slot(world, node, class_name, enabled))
}

/// Set or clear one custom presentation state on an element.
pub fn set_presentation_state(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    state_name: &str,
    enabled: bool,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    let custom_state: UIStateId = acacia_ui_style::intern_custom_state(state_name);
    Ok(state.write_custom_state_slot(world, node, custom_state, enabled))
}

/// Whether one custom presentation state is set on an element.
pub fn presentation_state(
    world: &World,
    state: &MountedUIInstance,
    element: Entity,
    state_name: &str,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    Ok(acacia_ui_style::custom_state_id(state_name)
        .is_some_and(|custom_state| state.custom_state_at(world, node, custom_state)))
}

/// The semantic command an invocation on `entity` stands for: the nearest
/// authored `command="--<name>"` at or above it, named with its `--`.
pub fn action_id_for_node(view: UITreeView<'_, '_>, entity: Entity) -> Option<UIActionId> {
    action_owner_for_node(view, entity).map(|(_, action)| action)
}

pub fn action_owner_for_node(view: UITreeView<'_, '_>, entity: Entity) -> Option<(Entity, UIActionId)> {
    let mut current = Some(entity);
    while let Some(node) = current {
        let el = view.element(node)?;
        if let Some(command) = el.authored_attribute("command") {
            let trimmed = command.trim();
            if trimmed.strip_prefix("--").is_some_and(|name| !name.is_empty()) {
                return Some((node, UIActionId::from_name(trimmed)));
            }
            if !trimmed.is_empty() {
                return None;
            }
        }
        if el
            .authored_attribute("commandfor")
            .is_some_and(|v| !v.trim().is_empty())
        {
            return None;
        }
        if el.tag == "button" && !view.parent(node).is_some_and(|p| view.tag(p) == "select") {
            return None;
        }
        current = view.parent(node);
    }
    None
}

#[cfg(test)]
#[path = "tests/presentation/mod.rs"]
mod tests;
