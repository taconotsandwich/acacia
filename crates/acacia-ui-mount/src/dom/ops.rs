//! Direct ECS DOM operations on mounted canvases and elements.

use std::sync::Arc;

use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_events::EngineEventQueue;
use acacia_ui_api::{
    DomRect, UIBindingWrite as ApiBindingWrite, UICollectionChange as ApiCollectionChange,
    UICollectionKey as ApiCollectionKey, UICollectionRecord as ApiCollectionRecord, UICommandError, UIListenerCallback,
    UIListenerHostKind, UIListenerId, UIListenerOptions, UIScrollAlignment, UIValue as ApiValue,
};
use acacia_ui_layout::DirtyFlags;
use acacia_value::Value;
use uuid::Uuid;

use super::element::CheckVisibilityOptions;
use crate::action_events::UIActionSink;
use crate::components::UIElement;
use crate::ecs_dom::UIWorldViews;
use crate::mounted::{UICollectionChange, UICollectionRecord, UISelectionKey};
use crate::presentation::{
    UIBindingValue, UIBindingWrite, clear_presentation_focus, element_of, element_owner, presentation_element_rect,
    presentation_number, presentation_text, set_presentation_number, set_presentation_text,
    try_presentation_close_popup, try_presentation_open_modal, try_presentation_open_popup,
};
use crate::systems::controls::{file, is_text_input, panels, picker};
use crate::{MountedUIInstance, UIDocumentStore};

pub fn with_action_sink<R>(world: &mut World, f: impl FnOnce(&mut World, Option<&mut UIActionSink<'_>>) -> R) -> R {
    let mut f = Some(f);
    if let Some(result) = world.resource_scope::<EngineEventQueue, _>(|world, queue| {
        let mut stream = UIActionSink::new(queue);
        f.take().expect("closure runs once")(world, Some(&mut stream))
    }) {
        result
    } else {
        f.take().expect("closure runs once")(world, None)
    }
}

/// Convert an owned API collection key into a mounted selection key.
pub fn to_selection_key(key: &ApiCollectionKey) -> UISelectionKey {
    match key {
        ApiCollectionKey::Integer(value) => UISelectionKey::Integer(*value),
        ApiCollectionKey::Text(value) => UISelectionKey::Text(value.clone()),
    }
}

/// Convert a mounted selection key back into an owned API collection key.
pub fn from_selection_key(key: &UISelectionKey) -> ApiCollectionKey {
    match key {
        UISelectionKey::Integer(value) => ApiCollectionKey::Integer(*value),
        UISelectionKey::Text(value) => ApiCollectionKey::Text(value.clone()),
    }
}

/// Convert an owned API [`ApiValue`] into a mounted [`UIBindingValue`].
pub fn to_binding_value(value: &ApiValue) -> Result<UIBindingValue, UICommandError> {
    match value {
        ApiValue::Boolean(v) => Ok(UIBindingValue::boolean(*v)),
        ApiValue::Integer(v) => Ok(UIBindingValue::integer(*v)),
        ApiValue::Number(v) => {
            if !v.is_finite() {
                return Err(UICommandError::WrongValueKind);
            }
            Ok(UIBindingValue::number(*v))
        }
        ApiValue::Text(v) => Ok(UIBindingValue::text(v.clone())),
        ApiValue::AssetId(bytes) => Ok(UIBindingValue::asset(AssetId::from_uuid(Uuid::from_bytes(*bytes)))),
        ApiValue::CollectionKey(key) => Ok(UIBindingValue::CollectionKey(to_selection_key(key))),
        ApiValue::CollectionKeys(keys) => Ok(UIBindingValue::CollectionKeys(
            keys.iter().map(to_selection_key).collect(),
        )),
        ApiValue::None | ApiValue::Color(_) | ApiValue::Vec2(_) | ApiValue::Vec3(_) | ApiValue::Vec4(_) => {
            Err(UICommandError::WrongValueKind)
        }
    }
}

/// Convert a mounted [`UIBindingValue`] back into an owned API [`ApiValue`].
pub fn from_binding_value(value: &UIBindingValue) -> ApiValue {
    match value {
        UIBindingValue::Value(Value::Bool(v)) => ApiValue::Boolean(*v),
        UIBindingValue::Value(Value::Int(v)) => ApiValue::Integer(*v),
        UIBindingValue::Value(Value::Float(v)) => ApiValue::Number(*v),
        UIBindingValue::Value(Value::String(v)) => ApiValue::Text(v.clone()),
        UIBindingValue::Value(Value::Asset(id)) => ApiValue::AssetId(*id.value().as_bytes()),
        UIBindingValue::CollectionKey(key) => ApiValue::CollectionKey(from_selection_key(key)),
        UIBindingValue::CollectionKeys(keys) => ApiValue::CollectionKeys(keys.iter().map(from_selection_key).collect()),
        UIBindingValue::Value(_) => ApiValue::None,
    }
}

/// Convert an owned API binding write into a mounted binding write.
pub fn to_binding_write(write: &ApiBindingWrite) -> Result<UIBindingWrite, UICommandError> {
    Ok(UIBindingWrite {
        binding: write.binding,
        value: to_binding_value(&write.value)?,
    })
}

/// Convert an owned API collection record into a mounted collection record,
/// refusing duplicate field identifiers in the same record.
pub fn to_collection_record(record: &ApiCollectionRecord) -> Result<UICollectionRecord, UICommandError> {
    let mut fields = Vec::with_capacity(record.fields.len());
    for field in &record.fields {
        if fields.iter().any(|(existing, _)| *existing == field.field) {
            return Err(UICommandError::TransactionRejected);
        }
        fields.push((field.field, to_binding_value(&field.value)?));
    }
    Ok(UICollectionRecord {
        key: to_selection_key(&record.key),
        parent: record.parent.as_ref().map(to_selection_key),
        fields,
    })
}

/// Convert an owned API collection diff into a mounted collection diff.
pub fn to_collection_change(change: &ApiCollectionChange) -> Result<UICollectionChange, UICommandError> {
    Ok(match change {
        ApiCollectionChange::Insert { record, after } => UICollectionChange::Insert {
            after: after.as_ref().map(to_selection_key),
            record: to_collection_record(record)?,
        },
        ApiCollectionChange::Update { key, fields } => {
            let mut converted = Vec::with_capacity(fields.len());
            for field in fields {
                if converted.iter().any(|(existing, _)| *existing == field.field) {
                    return Err(UICommandError::TransactionRejected);
                }
                converted.push((field.field, to_binding_value(&field.value)?));
            }
            UICollectionChange::Update {
                key: to_selection_key(key),
                fields: converted,
            }
        }
        ApiCollectionChange::Move { key, after } => UICollectionChange::Move {
            key: to_selection_key(key),
            after: after.as_ref().map(to_selection_key),
        },
        ApiCollectionChange::Remove(key) => UICollectionChange::Remove {
            key: to_selection_key(key),
        },
        ApiCollectionChange::Clear => UICollectionChange::Clear,
    })
}

/// Read an element's attribute value, including `id`, `class`, and `style`.
pub fn get_attribute(
    world: &World,
    state: &MountedUIInstance,
    element: Entity,
    name: &str,
) -> Result<Option<String>, UICommandError> {
    let node = element_of(world, state, element)?;
    let Some(el) = world.get::<UIElement>(node) else {
        return Err(UICommandError::UnknownElement);
    };
    if name.eq_ignore_ascii_case("id") {
        return Ok(el.id.clone().or_else(|| el.own_attribute("id").map(str::to_owned)));
    }
    if name.eq_ignore_ascii_case("class") {
        let classes = el.classes();
        if !classes.is_empty() || el.classes.is_some() {
            return Ok(Some(classes.join(" ")));
        }
        return Ok(el.own_attribute("class").map(str::to_owned));
    }
    let views = UIWorldViews::new(world);
    Ok(views.tree(state).value(node, name).map(str::to_owned))
}

/// Whether `element` currently carries attribute `name`.
pub fn has_attribute(
    world: &World,
    state: &MountedUIInstance,
    element: Entity,
    name: &str,
) -> Result<bool, UICommandError> {
    Ok(get_attribute(world, state, element, name)?.is_some())
}

/// Write an attribute on `element`, keeping `id`, `class`, and `style` in sync
/// with element metadata and style resolution.
pub fn set_attribute(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    name: &str,
    value: &str,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    if name.eq_ignore_ascii_case("id") {
        let changed = {
            let Some(el) = world.get_component_mut::<UIElement>(node) else {
                return Err(UICommandError::UnknownElement);
            };
            let next = Some(value.to_owned());
            if el.id == next {
                false
            } else {
                el.id = next;
                true
            }
        };
        let attr_changed = state.set_value_slot(world, node, "id", value);
        if changed {
            state.structural_readers.input_changed(node);
            state.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY | DirtyFlags::SEMANTICS_DIRTY);
        }
        return Ok(changed || attr_changed);
    }
    if name.eq_ignore_ascii_case("class") {
        let next: Vec<String> = value.split_whitespace().map(str::to_owned).collect();
        let changed = {
            let Some(el) = world.get_component_mut::<UIElement>(node) else {
                return Err(UICommandError::UnknownElement);
            };
            if el.classes() == next.as_slice() && el.classes.is_some() {
                false
            } else {
                el.classes = Some(next);
                true
            }
        };
        if changed {
            state.structural_readers.input_changed(node);
            state.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY);
        }
        return Ok(changed);
    }
    if name.eq_ignore_ascii_case("style") {
        let parsed = acacia_ui_style::parse_inline_style(value);
        let changed = {
            let Some(el) = world.get_component_mut::<UIElement>(node) else {
                return Err(UICommandError::UnknownElement);
            };
            if el.inline_declarations() == parsed.as_slice() && el.inline_style.is_some() {
                false
            } else {
                el.inline_style = Some(parsed);
                el.style_attribute = std::sync::OnceLock::new();
                true
            }
        };
        if changed {
            state.structural_readers.input_changed(node);
            state.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY);
        }
        return Ok(changed);
    }
    Ok(state.set_value_slot(world, node, name, value))
}

/// Remove attribute `name` from `element`.
pub fn remove_attribute(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    name: &str,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    if name.eq_ignore_ascii_case("id") {
        let changed = world
            .get_component_mut::<UIElement>(node)
            .and_then(|el| el.id.take())
            .is_some();
        let cleared = state.clear_value_slot(world, node, "id");
        if changed {
            state.structural_readers.input_changed(node);
            state.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY | DirtyFlags::SEMANTICS_DIRTY);
        }
        return Ok(changed || cleared);
    }
    if name.eq_ignore_ascii_case("class") {
        let changed = {
            let Some(el) = world.get_component_mut::<UIElement>(node) else {
                return Err(UICommandError::UnknownElement);
            };
            if el.classes().is_empty() && el.classes.is_some() {
                false
            } else {
                el.classes = Some(Vec::new());
                true
            }
        };
        if changed {
            state.structural_readers.input_changed(node);
            state.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY);
        }
        return Ok(changed);
    }
    if name.eq_ignore_ascii_case("style") {
        let changed = {
            let Some(el) = world.get_component_mut::<UIElement>(node) else {
                return Err(UICommandError::UnknownElement);
            };
            if el.inline_declarations().is_empty() && el.inline_style.is_some() {
                false
            } else {
                el.inline_style = Some(Vec::new());
                el.style_attribute = std::sync::OnceLock::new();
                true
            }
        };
        if changed {
            state.structural_readers.input_changed(node);
            state.mark_dirty_slot(world, node, DirtyFlags::STYLE_DIRTY);
        }
        return Ok(changed);
    }
    Ok(state.clear_value_slot(world, node, name))
}

/// Read an element's text content (working on both authored text slots and
/// dynamically created elements).
pub fn text_content(world: &World, state: &MountedUIInstance, element: Entity) -> Result<String, UICommandError> {
    let node = element_of(world, state, element)?;
    if state.text_slot_of(node).is_some() {
        return presentation_text(world, state, node);
    }
    Ok(state.direct_text_content(world, node).unwrap_or_default())
}

/// Replace an element's text content. Authored text slots write through
/// [`set_presentation_text`]; dynamically created or element-slot nodes write
/// their runtime display text slot cleanly.
pub fn set_text_content(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    value: &str,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    if state.text_slot_of(node).is_some() {
        return set_presentation_text(world, state, node, value);
    }
    if world.get::<UIElement>(node).is_none() {
        return Err(UICommandError::TopologyMutation);
    }
    let has_element_children = {
        let views = UIWorldViews::new(world);
        views.tree(state).element_children(node).next().is_some()
    };
    if has_element_children {
        return Err(UICommandError::TopologyMutation);
    }
    let changed = state.set_runtime_text_slot(world, node, Some(value));
    if changed {
        let needs_inline_stage =
            !state.inline_layout.manages(node) && !state.inline_layout.contexts.contains_key(&node) && {
                let views = UIWorldViews::new(world);
                let tree = views.tree(state);
                !is_text_input(tree, node) && !crate::systems::controls::select::is_select(tree, node)
            };
        if needs_inline_stage {
            state.queue_layout_subtree(node);
            crate::systems::inline_layout::stage_context(world, state, node);
        }
    }
    Ok(changed)
}

/// Read the string form of a control's `value` property.
pub fn get_value_string(world: &World, state: &MountedUIInstance, element: Entity) -> Result<String, UICommandError> {
    let node = element_of(world, state, element)?;
    let kind = {
        let views = UIWorldViews::new(world);
        let tree = views.tree(state);
        if is_text_input(tree, node) {
            ValueKind::TextInput
        } else if picker::picks_for(tree, node) {
            ValueKind::Picker
        } else if file::is_file(tree, node) {
            ValueKind::File
        } else {
            ValueKind::Other
        }
    };
    match kind {
        ValueKind::TextInput => presentation_text(world, state, node),
        ValueKind::Picker => {
            let views = UIWorldViews::new(world);
            Ok(picker::value(views.tree(state), node).to_owned())
        }
        ValueKind::File => {
            let views = UIWorldViews::new(world);
            Ok(file::value(views.tree(state), node).to_owned())
        }
        ValueKind::Other => {
            if let Ok(number) = presentation_number(world, state, node) {
                return Ok(number.to_string());
            }
            Ok(state.value_at(world, node, "value").unwrap_or_default())
        }
    }
}

/// Write the string form of a control's `value` property.
pub fn set_value_string(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    value: &str,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    let kind = {
        let views = UIWorldViews::new(world);
        let tree = views.tree(state);
        if is_text_input(tree, node) {
            ValueKind::TextInput
        } else if picker::picks_for(tree, node) {
            ValueKind::Picker
        } else if file::is_file(tree, node) {
            ValueKind::File
        } else {
            ValueKind::Other
        }
    };
    match kind {
        ValueKind::TextInput => set_presentation_text(world, state, node, value),
        ValueKind::Picker => Ok(picker::set_value(world, state, node, value)),
        ValueKind::File => file::set_value(world, state, node, value),
        ValueKind::Other => {
            if let Ok(parsed) = value.trim().parse::<f64>()
                && let Ok(changed) = set_presentation_number(world, state, node, parsed)
            {
                return Ok(changed);
            }
            Err(UICommandError::WrongValueKind)
        }
    }
}

enum ValueKind {
    TextInput,
    Picker,
    File,
    Other,
}

/// Read `readonly` on an element.
pub fn read_only(world: &World, state: &MountedUIInstance, element: Entity) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    Ok(matches!(
        state.value_at(world, node, "readonly").as_deref(),
        Some(v) if v != "false"
    ))
}

/// Write `readonly` on an element.
pub fn set_read_only(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    value: bool,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    if value {
        Ok(state.set_value_slot(world, node, "readonly", ""))
    } else {
        Ok(state.clear_value_slot(world, node, "readonly"))
    }
}

/// Read `inputmode` on an element.
pub fn input_mode(world: &World, state: &MountedUIInstance, element: Entity) -> Result<String, UICommandError> {
    let node = element_of(world, state, element)?;
    Ok(state.value_at(world, node, "inputmode").unwrap_or_default())
}

/// Write `inputmode` on an element.
pub fn set_input_mode(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    value: &str,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    if value.is_empty() {
        Ok(state.clear_value_slot(world, node, "inputmode"))
    } else {
        Ok(state.set_value_slot(world, node, "inputmode", value))
    }
}

/// Read `expanded` (for `<details>` or `aria-expanded`) on an element.
pub fn expanded(world: &World, state: &MountedUIInstance, element: Entity) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    let views = UIWorldViews::new(world);
    let tree = views.tree(state);
    if tree.tag(node) == "details" {
        return Ok(panels::expanded(tree, node));
    }
    Ok(tree.value(node, "aria-expanded") == Some("true"))
}

/// Write `expanded` on an element.
pub fn set_expanded(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    value: bool,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    let is_details = world.get::<UIElement>(node).is_some_and(|el| el.tag == "details");
    if is_details {
        Ok(panels::set_expanded(world, state, node, value))
    } else {
        Ok(state.set_value_slot(world, node, "aria-expanded", if value { "true" } else { "false" }))
    }
}

/// Whether `element` carries CSS class `token`.
pub fn class_contains(
    world: &World,
    state: &MountedUIInstance,
    element: Entity,
    token: &str,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    Ok(world
        .get::<UIElement>(node)
        .is_some_and(|el| el.classes().iter().any(|known| known == token)))
}

/// Replace `old_token` with `new_token` on `element` when `old_token` is present.
pub fn class_replace(
    world: &mut World,
    state: &mut MountedUIInstance,
    element: Entity,
    old_token: &str,
    new_token: &str,
) -> Result<bool, UICommandError> {
    let node = element_of(world, state, element)?;
    if !class_contains(world, state, node, old_token)? {
        return Ok(false);
    }
    if old_token != new_token {
        state.write_class_slot(world, node, old_token, false);
        state.write_class_slot(world, node, new_token, true);
    }
    Ok(true)
}

/// Element bounding box as a DOM [`DomRect`] in logical window coordinates.
pub fn get_bounding_client_rect(
    world: &World,
    state: &MountedUIInstance,
    element: Entity,
) -> Result<DomRect, UICommandError> {
    let rect = presentation_element_rect(world, state, element)?;
    Ok(DomRect {
        x: rect.x,
        y: rect.y,
        width: rect.width.get(),
        height: rect.height.get(),
    })
}

/// Whether `element` is visible, as `Element::check_visibility` answers.
pub fn check_visibility(
    world: &World,
    state: &MountedUIInstance,
    element: Entity,
    options: CheckVisibilityOptions,
) -> bool {
    let Ok(node) = element_of(world, state, element) else {
        return false;
    };
    let views = UIWorldViews::new(world);
    let tree = views.tree(state);
    if options.visibility_property {
        tree.is_shown(node)
    } else {
        tree.is_rendered(node)
    }
}

/// Current scroll offset `[x, y]` of `element` in logical pixels.
pub fn scroll_offset(world: &World, state: &MountedUIInstance, element: Entity) -> Result<[f32; 2], UICommandError> {
    let node = element_of(world, state, element)?;
    let views = UIWorldViews::new(world);
    let offset = views.tree(state).scroll_offset(node);
    Ok([
        if offset[0].is_finite() { offset[0] } else { 0.0 },
        if offset[1].is_finite() { offset[1] } else { 0.0 },
    ])
}

/// Current scroll extent `[width, height]` of `element` in logical pixels.
pub fn scroll_extent(world: &World, state: &MountedUIInstance, element: Entity) -> Result<[f32; 2], UICommandError> {
    let node = element_of(world, state, element)?;
    let views = UIWorldViews::new(world);
    let extent = crate::systems::scroll::area(state.scroll_view(&views), node).map_or([0.0, 0.0], |area| area.limit());
    Ok([
        if extent[0].is_finite() { extent[0] } else { 0.0 },
        if extent[1].is_finite() { extent[1] } else { 0.0 },
    ])
}

/// Blur `element` if it currently holds focus on its canvas.
pub fn blur_element(world: &mut World, canvas: Entity, element: Entity) -> Result<bool, UICommandError> {
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        let node = element_of(world, state, element)?;
        if state.focused_node != Some(node) {
            return Ok(false);
        }
        let changed = with_action_sink(world, |world, stream| {
            clear_presentation_focus(world, state, stream, canvas)
        });
        Ok(changed)
    })
    .unwrap_or(Err(UICommandError::UnknownElement))
}

/// Open `element` as a modal dialog (`showModal`), optionally anchored.
pub fn show_modal(
    world: &mut World,
    canvas: Entity,
    element: Entity,
    anchor: Option<Entity>,
) -> Result<bool, UICommandError> {
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        with_action_sink(world, |world, stream| {
            try_presentation_open_modal(world, state, stream, canvas, element, anchor)
        })
    })
    .unwrap_or(Err(UICommandError::UnknownElement))
}

/// Open `element` as a popover (`showPopover`), optionally anchored.
pub fn show_popover(
    world: &mut World,
    canvas: Entity,
    element: Entity,
    anchor: Option<Entity>,
) -> Result<bool, UICommandError> {
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        with_action_sink(world, |world, stream| {
            try_presentation_open_popup(world, state, stream, canvas, element, anchor)
        })
    })
    .unwrap_or(Err(UICommandError::UnknownElement))
}

/// Close an open dialog or popover (`close` / `hidePopover`).
pub fn close_popup(world: &mut World, canvas: Entity, element: Entity) -> Result<bool, UICommandError> {
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        with_action_sink(world, |world, stream| {
            try_presentation_close_popup(world, state, stream, canvas, element)
        })
    })
    .unwrap_or(Err(UICommandError::UnknownElement))
}

/// Toggle a popover open/closed (`togglePopover`), returning whether it is open
/// after the call.
pub fn toggle_popover(
    world: &mut World,
    canvas: Entity,
    element: Entity,
    force: Option<bool>,
) -> Result<bool, UICommandError> {
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        let node = element_of(world, state, element)?;
        let popup_node = {
            let views = UIWorldViews::new(world);
            crate::systems::controls::select::popup(views.tree(state), node).unwrap_or(node)
        };
        let is_open = state.popups.is_open(popup_node);
        let want_open = force.unwrap_or(!is_open);
        with_action_sink(world, |world, stream| {
            if want_open {
                let _ = try_presentation_open_popup(world, state, stream, canvas, node, None)?;
            } else {
                let _ = try_presentation_close_popup(world, state, stream, canvas, node)?;
            }
            Ok(state.popups.is_open(popup_node))
        })
    })
    .unwrap_or(Err(UICommandError::UnknownElement))
}

/// Scroll `element` into view inside its scroll ancestors.
pub fn scroll_into_view(
    world: &mut World,
    canvas: Entity,
    element: Entity,
    block: UIScrollAlignment,
    inline: UIScrollAlignment,
) -> Result<bool, UICommandError> {
    UIDocumentStore::with_instance_mut(world, canvas, |world, state| {
        with_action_sink(world, |world, stream| {
            crate::presentation::try_presentation_scroll_into_view(world, state, stream, canvas, element, block, inline)
        })
    })
    .unwrap_or(Err(UICommandError::UnknownElement))
}

/// Whether `canvas` currently owns mounted element `element`.
pub fn canvas_owns_element(world: &World, canvas: Entity, element: Entity) -> bool {
    world.get_resource::<UIDocumentStore>().is_some_and(|store| {
        store
            .get(canvas)
            .is_some_and(|state| state.resolve(world, element).is_ok())
    })
}

/// Whether `listener` is registered on `element` under `canvas`.
pub fn canvas_owns_listener(world: &World, canvas: Entity, element: Entity, listener: UIListenerId) -> bool {
    UIDocumentStore::owns_listener(world, canvas, element, listener)
}

/// Register a DOM listener on `element` under `canvas` using shared `&World`
/// access.
pub fn add_canvas_event_listener(
    world: &World,
    canvas: Entity,
    element: Entity,
    event_type: &str,
    options: UIListenerOptions,
    callback: Arc<dyn UIListenerCallback>,
) -> Option<UIListenerId> {
    let store = world.get_resource::<UIDocumentStore>()?;
    let state = store.get(canvas)?;
    state
        .add_event_listener_in_world(world, element, event_type, options, callback)
        .ok()
        .filter(|id| id.value() != 0)
}

/// Remove a DOM listener from `element` under `canvas` using shared `&World`
/// access.
pub fn remove_canvas_event_listener(world: &World, canvas: Entity, element: Entity, listener: UIListenerId) -> bool {
    let Some(store) = world.get_resource::<UIDocumentStore>() else {
        return false;
    };
    let Some(state) = store.get(canvas) else {
        return false;
    };
    state.remove_event_listener_in_world(world, element, listener)
}

/// Remove every DOM listener owned by `owner` (or `instance`).
pub fn remove_listeners_of(world: &mut World, owner: UIListenerHostKind, instance: Option<u64>) {
    UIDocumentStore::remove_listeners_of(world, owner, instance);
}

/// Find the owning canvas of `element` when `canvas == Entity::PLACEHOLDER`, or
/// return `canvas` directly.
pub fn resolve_canvas(world: &World, canvas: Entity, element: Entity) -> Result<Entity, UICommandError> {
    if canvas != Entity::PLACEHOLDER {
        return Ok(canvas);
    }
    let Some(store) = world.get_resource::<UIDocumentStore>() else {
        return Err(UICommandError::UnknownElement);
    };
    element_owner(world, &store, element)
}

/// Dispatch a synthetic DOM [`acacia_ui_api::UIEvent`] on `element` along its
/// `Parent` chain, returning `true` when the event was not canceled
/// (`!event.default_prevented()`).
pub fn dispatch_event(
    world: &mut World,
    canvas: Entity,
    element: Entity,
    event: &mut acacia_ui_api::UIEvent,
) -> Result<bool, UICommandError> {
    let (target, authored_id, window) = {
        let Some(store) = world.get_resource::<UIDocumentStore>() else {
            return Err(UICommandError::UnknownElement);
        };
        let Some(state) = store.get(canvas) else {
            return Err(UICommandError::UnknownElement);
        };
        let target = state.resolve(world, element).map_err(UICommandError::from)?;
        let authored_id = world
            .get::<UIElement>(target)
            .and_then(|el| el.authored_id().map(str::to_owned))
            .unwrap_or_default();
        (target, authored_id, state.target_window.0)
    };
    let outcome = crate::action_events::dispatch::dispatch_synthetic(world, canvas, target, window, authored_id, event);
    Ok(!outcome.default_prevented)
}
