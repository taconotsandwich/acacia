//! Projecting mounted state into the frame's published snapshot.
//!
//! The projection copies what a declared element holds, not how it came to
//! hold it. There is no style, no cascade, no layout tree and no document node
//! anywhere in the result: an element publishes its value, its gates, its
//! selection, its custom states, the binding slots it reads, where it ended up
//! and how far it has scrolled. That is the whole closed schema, and it is the
//! same schema every language surface reads.

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{
    UIBindingReadback, UIBool, UICollectionKey, UICustomStateEntry, UIDocumentInstanceId, UIElementId,
    UIElementSnapshot, UIExtent, UIOptionElementId, UIOptionElementRect, UIOptionI64, UIValue,
};
use acacia_window::WindowId;

use super::arena::UIMessageArena;
use super::snapshot::UIDocumentSnapshot;
use super::value::{collection_key, wire_value};
use acacia_ui_mount::mounted::{MountedUIInstance, UIDocumentStore};
use acacia_ui_mount::presentation::{
    FocusPath, focus_paths, presentation_binding, presentation_checked, presentation_element_rect,
    presentation_enabled, presentation_number, presentation_selected_index, presentation_selected_keys,
    presentation_text, presentation_visible,
};
use acacia_ui_mount::systems::{canvas_window_frame, scroll};

/// What one mount's published document was projected from, besides the
/// declarations: which mount it is, how far its state had moved, what held
/// focus, and where on which window its boxes land.
///
/// A frame whose mounts all carry the marks the last projection saw, under the
/// same declarations and with no command retired, would project exactly the
/// documents already published.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct UIMountMark {
    canvas: Entity,
    instance: UIDocumentInstanceId,
    generation: u32,
    revision: u64,
    focused: Option<u32>,
    mount: Option<acacia_ui_mount::UICanvasMount>,
    window: WindowId,
    frame: Option<([f32; 4], (f32, f32))>,
}

/// The mark every mounted instance carries now, in store order.
pub(super) fn mount_marks(world: &World, store: &UIDocumentStore) -> Vec<UIMountMark> {
    store
        .iter()
        .map(|(&canvas, state)| UIMountMark {
            canvas,
            instance: state.document_instance(),
            generation: state.generation(),
            revision: state.presentation_revision,
            focused: state.focused_node,
            mount: state.mount.map(|mount| mount.target),
            window: state.target_window,
            frame: canvas_window_frame(world, state),
        })
        .collect()
}

/// One entry per mounted instance, each carrying the declared elements it owns.
///
/// Declarations are global and instances are disjoint, so every declared
/// element appears under exactly one instance -- or under none, once the mount
/// that issued it is gone. The declarations are held in slot order and an
/// instance answers for a few slot ranges, so each instance reads only the
/// declarations that fall inside its own ranges.
pub(super) fn project(
    world: &World,
    store: &UIDocumentStore,
    declared: &[UIElementId],
    out: &mut UIMessageArena,
) -> Vec<UIDocumentSnapshot> {
    let focus = focus_paths(store);
    store
        .iter()
        .map(|(&canvas, state)| {
            let elements = state
                .slot_ranges()
                .flat_map(|slots| {
                    let start = declared.partition_point(|element| element.slot < slots.start);
                    let end = declared.partition_point(|element| element.slot < slots.end);
                    &declared[start..end]
                })
                .filter_map(|&element| {
                    let node = state.resolve(element).ok()?;
                    Some(project_element(world, state, element, node, &focus, out))
                })
                .collect();
            UIDocumentSnapshot {
                canvas,
                document_instance: state.document_instance(),
                generation: state.generation(),
                root: state.identify(state.root()),
                focused: focus
                    .iter()
                    .find(|path| path.contains_canvas(canvas))
                    .map_or_else(UIOptionElementId::none, |path| UIOptionElementId::some(path.focused)),
                elements,
            }
        })
        .collect()
}

/// Everything one declared element publishes for the frame.
fn project_element(
    world: &World,
    state: &MountedUIInstance,
    element: UIElementId,
    node: u32,
    focus: &[FocusPath],
    out: &mut UIMessageArena,
) -> UIElementSnapshot {
    let keys: Vec<UICollectionKey> = presentation_selected_keys(state, element)
        .unwrap_or_default()
        .iter()
        .map(|key| collection_key(key, out))
        .collect();
    let states: Vec<UICustomStateEntry> = state
        .custom_states_at(node)
        .iter()
        .map(|&custom| UICustomStateEntry {
            state: custom,
            enabled: UIBool::TRUE,
        })
        .collect();
    let bindings = element_bindings(state, node, out);
    let [scroll_x, scroll_y] = state
        .view()
        .live_node(node)
        .map_or([0.0, 0.0], |live| live.state().scroll_offset);
    let [extent_x, extent_y] = scroll::area(state.scroll_view(), node).map_or([0.0, 0.0], |area| area.limit());
    UIElementSnapshot {
        element,
        mounted_generation: state.generation(),
        enabled: UIBool::new(presentation_enabled(state, element).unwrap_or(false)),
        visible: UIBool::new(presentation_visible(state, element).unwrap_or(false)),
        focus_within: UIBool::new(focus.iter().any(|path| path.contains(element))),
        value: element_value(state, element, out),
        selected_index: UIOptionI64::from(presentation_selected_index(state, element).unwrap_or_default()),
        selected_keys: out.push_slice(&keys),
        custom_states: out.push_slice(&states),
        bindings: out.push_slice(&bindings),
        rect: presentation_element_rect(world, state, element)
            .map_or_else(|_| UIOptionElementRect::none(), UIOptionElementRect::some),
        scroll_x: finite(scroll_x),
        scroll_y: finite(scroll_y),
        scroll_extent_x: UIExtent::new(extent_x).unwrap_or(UIExtent::ZERO),
        scroll_extent_y: UIExtent::new(extent_y).unwrap_or(UIExtent::ZERO),
    }
}

/// The canonical typed value of one element.
///
/// A control has one value, and which facet that is depends on what the control
/// is: a toggle's value is whether it is checked, a slider's is its number, and
/// an element that holds a writable text run has that text. Anything else has
/// no value, which is a value of its own rather than a refusal.
fn element_value(state: &MountedUIInstance, element: UIElementId, out: &mut UIMessageArena) -> UIValue {
    if let Ok(checked) = presentation_checked(state, element) {
        return UIValue::boolean(checked);
    }
    if let Ok(number) = presentation_number(state, element) {
        return UIValue::number(number);
    }
    match presentation_text(state, element) {
        Ok(text) => UIValue::text(out.push_str(&text)),
        Err(_) => UIValue::none(),
    }
}

/// What every binding slot this element reads currently holds.
///
/// An element bound several times reads several slots; a slot nothing has
/// committed into publishes nothing, because a slot with no value says only
/// that the document was never told one.
fn element_bindings(state: &MountedUIInstance, node: u32, out: &mut UIMessageArena) -> Vec<UIBindingReadback> {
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
            Some(UIBindingReadback {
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
    if value.is_finite() { value } else { 0.0 }
}
