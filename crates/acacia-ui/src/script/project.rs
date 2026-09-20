//! Projecting mounted state into the frame's published snapshot.
//!
//! The projection copies what a declared element holds, not how it came to
//! hold it. There is no style, no cascade, no layout tree and no document node
//! anywhere in the result: an element publishes its value, its gates, its
//! selection, its custom states, the binding slots it reads, where it ended up
//! and how far it has scrolled. That is the whole closed schema, and it is the
//! same schema every language surface reads.

use acacia_ecs::World;
use acacia_ui_api::{
    UiBindingReadback, UiBool, UiCollectionKey, UiCustomStateEntry, UiElementId, UiElementSnapshot,
    UiExtent, UiOptionElementId, UiOptionElementRect, UiOptionI64, UiValue,
};

use super::arena::UiMessageArena;
use super::snapshot::UiDocumentSnapshot;
use super::value::{collection_key, wire_value};
use crate::mounted::{MountedUiInstance, UiDocumentStore};
use crate::presentation::{
    presentation_binding, presentation_checked, presentation_element_rect, presentation_enabled,
    presentation_number, presentation_selected_index, presentation_selected_keys,
    presentation_text, presentation_visible,
};
use crate::systems::scroll;

/// One entry per mounted instance, each carrying the declared elements it owns.
///
/// Declarations are global and instances are disjoint, so every declared
/// element appears under exactly one instance -- or under none, once the mount
/// that issued it is gone.
pub(super) fn project(
    world: &World,
    store: &UiDocumentStore,
    declared: &[UiElementId],
    out: &mut UiMessageArena,
) -> Vec<UiDocumentSnapshot> {
    store
        .iter()
        .map(|(&canvas, state)| {
            let elements = declared
                .iter()
                .filter_map(|&element| {
                    let node = state.resolve(element).ok()?;
                    Some(project_element(world, state, element, node, out))
                })
                .collect();
            UiDocumentSnapshot {
                canvas,
                document_instance: state.document_instance(),
                generation: state.generation(),
                focused: state
                    .focused_node
                    .map_or_else(UiOptionElementId::none, |node| {
                        UiOptionElementId::some(state.identify(node))
                    }),
                elements,
            }
        })
        .collect()
}

/// Everything one declared element publishes for the frame.
fn project_element(
    world: &World,
    state: &MountedUiInstance,
    element: UiElementId,
    node: u32,
    out: &mut UiMessageArena,
) -> UiElementSnapshot {
    let keys: Vec<UiCollectionKey> = presentation_selected_keys(state, element)
        .unwrap_or_default()
        .iter()
        .map(|key| collection_key(key, out))
        .collect();
    let states: Vec<UiCustomStateEntry> = state
        .custom_states_at(node)
        .iter()
        .map(|&custom| UiCustomStateEntry {
            state: custom,
            enabled: UiBool::TRUE,
        })
        .collect();
    let bindings = element_bindings(state, node, out);
    let [scroll_x, scroll_y] = state.nodes[node as usize].scroll_offset;
    let [extent_x, extent_y] =
        scroll::area(state.scroll_view(), node).map_or([0.0, 0.0], |area| area.limit());
    UiElementSnapshot {
        element,
        mounted_generation: state.generation(),
        enabled: UiBool::new(presentation_enabled(state, element).unwrap_or(false)),
        visible: UiBool::new(presentation_visible(state, element).unwrap_or(false)),
        value: element_value(state, element, out),
        selected_index: UiOptionI64::from(
            presentation_selected_index(state, element).unwrap_or_default(),
        ),
        selected_keys: out.push_slice(&keys),
        custom_states: out.push_slice(&states),
        bindings: out.push_slice(&bindings),
        rect: presentation_element_rect(world, state, element)
            .map_or_else(|_| UiOptionElementRect::none(), UiOptionElementRect::some),
        scroll_x: finite(scroll_x),
        scroll_y: finite(scroll_y),
        scroll_extent_x: UiExtent::new(extent_x).unwrap_or(UiExtent::ZERO),
        scroll_extent_y: UiExtent::new(extent_y).unwrap_or(UiExtent::ZERO),
    }
}

/// The canonical typed value of one element.
///
/// A control has one value, and which facet that is depends on what the control
/// is: a toggle's value is whether it is checked, a slider's is its number, and
/// an element that holds a writable text run has that text. Anything else has
/// no value, which is a value of its own rather than a refusal.
fn element_value(
    state: &MountedUiInstance,
    element: UiElementId,
    out: &mut UiMessageArena,
) -> UiValue {
    if let Ok(checked) = presentation_checked(state, element) {
        return UiValue::boolean(checked);
    }
    if let Ok(number) = presentation_number(state, element) {
        return UiValue::number(number);
    }
    match presentation_text(state, element) {
        Ok(text) => UiValue::text(out.push_str(&text)),
        Err(_) => UiValue::none(),
    }
}

/// What every binding slot this element reads currently holds.
///
/// An element bound several times reads several slots; a slot nothing has
/// committed into publishes nothing, because a slot with no value says only
/// that the document was never told one.
fn element_bindings(
    state: &MountedUiInstance,
    node: u32,
    out: &mut UiMessageArena,
) -> Vec<UiBindingReadback> {
    let mut slots: Vec<u32> = state
        .bound_elements
        .iter()
        .filter(|binding| binding.element == node)
        .map(|binding| binding.slot)
        .collect();
    slots.sort_unstable();
    slots.dedup();
    slots
        .into_iter()
        .filter_map(|slot| {
            let declared = state.binding_slots.get(slot as usize)?;
            let held = presentation_binding(state, declared.id).ok()??;
            Some(UiBindingReadback {
                binding: declared.id,
                value: wire_value(&held, out),
            })
        })
        .collect()
}

/// A scroll offset the record can carry.
///
/// The record's own constraint is that its coordinates are finite; a mount that
/// has not been laid out has no offset rather than one that cannot be encoded.
fn finite(value: f32) -> f32 {
    if value.is_finite() {
        value
    } else {
        0.0
    }
}
