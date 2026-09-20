//! Applying one frame's queued presentation commands.
//!
//! Every command in the queue is answered, in the order it was written, with
//! exactly one [`UiCommandResult`] carrying the identity the queue gave it. A
//! command that names nothing mounted is refused rather than dropped, so a
//! caller that queued four commands always reads four results back and never
//! has to infer which one went missing.
//!
//! Nothing here decides what a facet means: each command is routed to the
//! mounted instance that owns its target and handed to the presentation
//! surface, which is the same surface a direct Rust caller and a managed caller
//! reach. What this adds is the routing -- which of the mounted instances a
//! handle belongs to -- and the translation between the wire value and the
//! mounted one.

#[path = "collection_focus.rs"]
mod collection_focus;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{
    UiBindingId, UiBindingReadback, UiBindingUpdate, UiCollectionKey, UiCommandError,
    UiCommandResult, UiCommandResultValue, UiCommandResultValueData, UiDocumentInstanceId,
    UiElementId, UiElementRect, UiFocusDirection, UiHitTestResult, UiOptionCollectionKey,
    UiPresentationCommand, UiPresentationCommandData, UiSliceRef, UiValue, UiValueData,
};

use super::arena::{arena_slice, UiMessageArena};
use super::collection::{apply_collection_diff, replace_collection};
use super::value::{arena_text, binding_value, collection_key, selection_key, wire_value};
use crate::action_stream::UiActionStream;
use crate::mounted::{MountedUiInstance, UiDocumentStore, UiHandleRefusal, UiSelectionKey};
use crate::presentation::{
    apply_presentation_bindings, clear_presentation_focus, clear_presentation_style,
    move_presentation_focus, presentation_binding, presentation_checked, presentation_element_rect,
    presentation_enabled, presentation_hit_test, presentation_number, presentation_selected_index,
    presentation_selected_key, presentation_selected_keys, presentation_text, presentation_visible,
    set_presentation_binding, set_presentation_checked, set_presentation_class,
    set_presentation_enabled, set_presentation_number, set_presentation_selected_index,
    set_presentation_selected_key, set_presentation_selected_keys, set_presentation_style,
    set_presentation_text, set_presentation_visible, try_presentation_close_popup,
    try_presentation_focus, try_presentation_open_popup, try_presentation_scroll_into_view,
    UiBindingWrite,
};

/// Apply `commands` and answer one result per command, in the same order.
///
/// `arena` holds the bytes the commands' references name; anything a result
/// carries that is not fixed-size is written into `out`, which is the arena the
/// published snapshot will own.
pub(super) fn apply_commands(
    world: &World,
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionStream>,
    commands: &[UiPresentationCommand],
    arena: &[u8],
    out: &mut UiMessageArena,
) -> Vec<UiCommandResult> {
    let mut stream = stream;
    let mut results = Vec::with_capacity(commands.len());
    for command in commands {
        // A command whose identity cannot be read cannot be answered: no
        // result would name it. The queue only ever holds records it wrote
        // itself, so this is unreachable rather than merely unlikely.
        let Ok(id) = command.command() else {
            continue;
        };
        let outcome = match command.data() {
            Ok(data) => apply_one(world, store, stream.as_deref_mut(), arena, out, data),
            Err(_) => Err(UiCommandError::WrongValueKind),
        };
        results.push(match outcome {
            Ok(value) => UiCommandResult::served(id, value),
            Err(error) => UiCommandResult::refused(id, error),
        });
    }
    // A collection edit can prune selection before a later command selects
    // its replacement. Publish the committed selection once, so consumers
    // do not turn that intermediate empty selection into an authoring action.
    for (&canvas, state) in store.iter_mut() {
        crate::systems::selection_actions::flush(
            state,
            stream.as_deref_mut(),
            canvas,
            acacia_ui_api::UiActionModifiers::EMPTY,
        );
    }
    results
}

/// Apply one decoded command.
///
/// Each arm is one call: the work of a command lives in the helper it names, so
/// this stays a routing table between the closed command set and the
/// presentation surface rather than a place where behaviour accumulates.
fn apply_one(
    world: &World,
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionStream>,
    arena: &[u8],
    out: &mut UiMessageArena,
    data: UiPresentationCommandData,
) -> Result<UiCommandResultValue, UiCommandError> {
    use UiPresentationCommandData as Command;
    match data {
        Command::TryFocusCollectionItem(args) => {
            collection_focus::focus(store, stream, args, arena)
        }
        Command::TryGetTreeExpanded(args) => boolean_value(read(store, args.element, |state| {
            super::tree::expanded(state, args, arena)
        })),
        Command::TrySetTreeExpanded(args) => changed(write(store, args.element, |state| {
            super::tree::set_expanded(state, args, arena)
        })),
        Command::TryGetDocumentInstance(_)
        | Command::TryFindElement(_)
        | Command::TryFindCollectionItem(_)
        | Command::TryGetCollectionCount(_)
        | Command::ResolveState(_) => super::query::apply(store, arena, data),
        Command::TryGetText(args) => text_value(
            read(store, args.element, |state| {
                presentation_text(state, args.element)
            }),
            out,
        ),
        Command::TrySetText(args) => changed(write(store, args.element, |state| {
            set_presentation_text(state, args.element, arena_text(arena, args.text)?)
        })),
        Command::TryGetNumber(args) => number_value(read(store, args.element, |state| {
            presentation_number(state, args.element)
        })),
        Command::TrySetNumber(args) => changed(write(store, args.element, |state| {
            set_presentation_number(state, args.element, args.number)
        })),
        Command::TryGetChecked(args) => boolean_value(read(store, args.element, |state| {
            presentation_checked(state, args.element)
        })),
        Command::TrySetChecked(args) => changed(write(store, args.element, |state| {
            set_presentation_checked(state, args.element, args.enabled.get())
        })),
        Command::TryGetSelectedIndex(args) => index_value(read(store, args.element, |state| {
            presentation_selected_index(state, args.element)
        })),
        Command::TrySetSelectedIndex(args) => changed(write(store, args.element, |state| {
            set_presentation_selected_index(state, args.element, args.index.get())
        })),
        Command::TryGetSelectedKey(args) => key_value(
            read(store, args.element, |state| {
                presentation_selected_key(state, args.element)
            }),
            out,
        ),
        Command::TrySetSelectedKey(args) => changed(write(store, args.element, |state| {
            set_presentation_selected_key(state, args.element, optional_key(args.key, arena)?)
        })),
        Command::TryGetSelectedKeys(args) => keys_value(
            read(store, args.element, |state| {
                presentation_selected_keys(state, args.element)
            }),
            out,
        ),
        Command::TrySetSelectedKeys(args) => changed(write(store, args.element, |state| {
            set_presentation_selected_keys(state, args.element, &decode_keys(args.keys, arena)?)
        })),
        Command::TryGetEnabled(args) => boolean_value(read(store, args.element, |state| {
            presentation_enabled(state, args.element)
        })),
        Command::TrySetEnabled(args) => changed(write(store, args.element, |state| {
            set_presentation_enabled(state, args.element, args.enabled.get())
        })),
        Command::TryGetVisible(args) => boolean_value(read(store, args.element, |state| {
            presentation_visible(state, args.element)
        })),
        Command::TrySetVisible(args) => changed(write(store, args.element, |state| {
            set_presentation_visible(state, args.element, args.enabled.get())
        })),
        Command::TryGetState(args) => boolean_value(read(store, args.element, |state| {
            state
                .custom_state(args.element, args.state)
                .map_err(refusal)
        })),
        Command::TrySetState(args) => changed(write(store, args.element, |state| {
            state
                .write_custom_state(args.element, args.state, args.enabled.get())
                .map_err(refusal)
        })),
        Command::TrySetClass(args) => changed(write(store, args.element, |state| {
            set_presentation_class(
                state,
                args.element,
                arena_text(arena, args.class)?,
                args.enabled.get(),
            )
        })),
        Command::TrySetStyle(args) => changed(write(store, args.element, |state| {
            set_presentation_style(state, args.element, args.property, &args.value, arena)
        })),
        Command::TryClearStyle(args) => changed(write(store, args.element, |state| {
            clear_presentation_style(state, args.element, args.property)
        })),
        Command::TryFocus(args) => focus_element(store, stream, args.element),
        Command::ClearFocus(args) => clear_window_focus(store, stream, args.window),
        Command::MoveFocus(args) => move_window_focus(store, stream, args.window, args.direction),
        Command::TryGetElementRect(args) => rect_value(read(store, args.element, |state| {
            presentation_element_rect(world, state, args.element)
        })),
        Command::TrySetBinding(args) => set_binding(
            store,
            args.document_instance,
            args.binding,
            args.value,
            arena,
        ),
        Command::TryGetBinding(args) => {
            get_binding(store, args.document_instance, args.binding, out)
        }
        Command::ApplyBindings(args) => {
            apply_binding_batch(store, args.document_instance, args.updates, arena)
        }
        Command::HitTestWindow(args) => hit_value(hit_test(
            world,
            store,
            args.window,
            [args.window_x, args.window_y],
        )),
        Command::TryOpenPopup(args) => open_popup(store, stream, args.popup, args.anchor.get()),
        Command::TryClosePopup(args) => close_popup(store, stream, args.element),
        Command::ReplaceCollection(args) => replace_collection(
            store,
            args.document_instance,
            args.collection,
            args.records,
            arena,
        ),
        Command::ApplyCollectionDiff(args) => apply_collection_diff(
            store,
            args.document_instance,
            args.collection,
            args.changes,
            arena,
        ),
        Command::TrySetScrollOffset(args) => {
            let canvas = owner(store, args.element)?;
            let state = store
                .get_mut(canvas)
                .ok_or(UiCommandError::UnknownElement)?;
            changed(crate::presentation::try_presentation_set_scroll_offset(
                state,
                stream,
                canvas,
                args.element,
                [args.x, args.y],
            ))
        }
        Command::TryScrollIntoView(args) => {
            let canvas = owner(store, args.element)?;
            let state = store
                .get_mut(canvas)
                .ok_or(UiCommandError::UnknownElement)?;
            changed(try_presentation_scroll_into_view(
                state,
                stream,
                canvas,
                args.element,
                args.block,
                args.inline,
            ))
        }
    }
}

/// A mounted-layer refusal, in the closed command terms.
fn refusal(handle: UiHandleRefusal) -> UiCommandError {
    handle.into()
}

/// The canvas whose mount answers for `element`.
///
/// Slot ranges are globally unique, so at most one mounted instance claims a
/// handle: an instance that does not claim it says so, and one that claims the
/// slot but at another generation says the element is gone. Those are different
/// answers and are kept different.
pub(super) fn owner(
    store: &UiDocumentStore,
    element: UiElementId,
) -> Result<Entity, UiCommandError> {
    let mut stale = false;
    for (&canvas, state) in store.iter() {
        match state.resolve(element) {
            Ok(_) => return Ok(canvas),
            Err(UiHandleRefusal::ForeignInstance) => continue,
            Err(_) => stale = true,
        }
    }
    if stale {
        return Err(UiCommandError::StaleGeneration);
    }
    Err(UiCommandError::UnknownElement)
}

/// Read one facet of the instance that owns `element`.
fn read<T>(
    store: &UiDocumentStore,
    element: UiElementId,
    read: impl FnOnce(&MountedUiInstance) -> Result<T, UiCommandError>,
) -> Result<T, UiCommandError> {
    let canvas = owner(store, element)?;
    let state = store.get(canvas).ok_or(UiCommandError::UnknownElement)?;
    read(state)
}

/// Write one facet of the instance that owns `element`.
fn write<T>(
    store: &mut UiDocumentStore,
    element: UiElementId,
    write: impl FnOnce(&mut MountedUiInstance) -> Result<T, UiCommandError>,
) -> Result<T, UiCommandError> {
    let canvas = owner(store, element)?;
    let state = store
        .get_mut(canvas)
        .ok_or(UiCommandError::UnknownElement)?;
    write(state)
}

/// The canvases mounted on `window`, topmost first.
///
/// This is the order the pointer meets them in: `sort_order` ascending is the
/// order a window draws its canvases, so reversing it puts the canvas drawn
/// over the others first. A window command therefore reaches the same canvas a
/// click on that window would.
fn window_canvases(store: &UiDocumentStore, window: u64) -> Vec<Entity> {
    let mut canvases: Vec<(i32, Entity)> = store
        .iter()
        .filter(|(_, state)| state.target_window.0 == window)
        .map(|(&canvas, state)| (state.sort_order, canvas))
        .collect();
    canvases.sort_by(|left, right| right.cmp(left));
    canvases.into_iter().map(|(_, canvas)| canvas).collect()
}

/// Focus the element, publishing the focus change on the stream.
fn focus_element(
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionStream>,
    element: UiElementId,
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvas = owner(store, element)?;
    let state = store
        .get_mut(canvas)
        .ok_or(UiCommandError::UnknownElement)?;
    try_presentation_focus(state, stream, canvas, element).map(|_| UiCommandResultValue::none())
}

/// Open a popup, publishing the open on the stream.
fn open_popup(
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionStream>,
    element: UiElementId,
    anchor: Option<UiElementId>,
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvas = owner(store, element)?;
    let state = store
        .get_mut(canvas)
        .ok_or(UiCommandError::UnknownElement)?;
    try_presentation_open_popup(state, stream, canvas, element, anchor)
        .map(|_| UiCommandResultValue::none())
}

/// Close a popup and everything it opened, publishing each close on the stream.
fn close_popup(
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionStream>,
    element: UiElementId,
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvas = owner(store, element)?;
    let state = store
        .get_mut(canvas)
        .ok_or(UiCommandError::UnknownElement)?;
    try_presentation_close_popup(state, stream, canvas, element)
        .map(|_| UiCommandResultValue::none())
}

/// Clear focus on every canvas the window holds.
///
/// A window holds its canvases together: focus is seated on one of them, and
/// clearing the window's focus is clearing it wherever it sits.
fn clear_window_focus(
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionStream>,
    window: u64,
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvases = window_canvases(store, window);
    if canvases.is_empty() {
        return Err(UiCommandError::UnknownElement);
    }
    let mut stream = stream;
    for canvas in canvases {
        if let Some(state) = store.get_mut(canvas) {
            clear_presentation_focus(state, stream.as_deref_mut(), canvas);
        }
    }
    Ok(UiCommandResultValue::none())
}

/// Move focus on the topmost canvas of the window that has somewhere to move
/// it to, answering the element that now holds it.
fn move_window_focus(
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionStream>,
    window: u64,
    direction: UiFocusDirection,
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvases = window_canvases(store, window);
    if canvases.is_empty() {
        return Err(UiCommandError::UnknownElement);
    }
    let mut stream = stream;
    for canvas in canvases {
        let Some(state) = store.get_mut(canvas) else {
            continue;
        };
        if let Some(element) =
            move_presentation_focus(state, stream.as_deref_mut(), canvas, direction)
        {
            return Ok(UiCommandResultValue::new(
                UiCommandResultValueData::Element(element),
            ));
        }
    }
    Ok(UiCommandResultValue::none())
}

/// What is under a point on a window.
///
/// The topmost canvas that has something under the point answers; when none
/// does, the topmost canvas answers that nothing was hit, which is an answer
/// about the window rather than a refusal.
fn hit_test(
    world: &World,
    store: &UiDocumentStore,
    window: u64,
    position: [f32; 2],
) -> Result<UiHitTestResult, UiCommandError> {
    let canvases = window_canvases(store, window);
    let mut empty = None;
    for canvas in canvases {
        let Some(state) = store.get(canvas) else {
            continue;
        };
        let hit = presentation_hit_test(world, state, position);
        if hit.element.is_present() {
            return Ok(hit);
        }
        empty.get_or_insert(hit);
    }
    empty.ok_or(UiCommandError::UnknownElement)
}

/// The explicitly requested mounted document, if it declares `binding`.
fn binding_owner(
    store: &UiDocumentStore,
    document_instance: UiDocumentInstanceId,
    binding: UiBindingId,
) -> Result<Entity, UiCommandError> {
    store
        .iter()
        .find(|(_, state)| {
            state.document_instance() == document_instance && state.binding_slot(binding).is_some()
        })
        .map(|(&canvas, _)| canvas)
        .ok_or(UiCommandError::UnknownElement)
}

/// Write one binding slot.
fn set_binding(
    store: &mut UiDocumentStore,
    document_instance: UiDocumentInstanceId,
    binding: UiBindingId,
    value: UiValue,
    arena: &[u8],
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvas = binding_owner(store, document_instance, binding)?;
    let value = binding_value(value, arena)?;
    let state = store
        .get_mut(canvas)
        .ok_or(UiCommandError::UnknownElement)?;
    set_presentation_binding(state, binding, value).map(|_| UiCommandResultValue::none())
}

/// Read what one binding slot holds.
fn get_binding(
    store: &UiDocumentStore,
    document_instance: UiDocumentInstanceId,
    binding: UiBindingId,
    out: &mut UiMessageArena,
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvas = binding_owner(store, document_instance, binding)?;
    let state = store.get(canvas).ok_or(UiCommandError::UnknownElement)?;
    let held = presentation_binding(state, binding)?;
    let value = held.map_or_else(UiValue::none, |value| wire_value(&value, out));
    Ok(UiCommandResultValue::new(
        UiCommandResultValueData::Binding(UiBindingReadback { binding, value }),
    ))
}

/// Write many binding slots as one transaction.
///
/// A batch that cannot be decoded is rejected as a whole, in the same terms a
/// batch the presentation surface refuses is rejected: nothing is applied and
/// the caller is told that nothing was.
fn apply_binding_batch(
    store: &mut UiDocumentStore,
    document_instance: UiDocumentInstanceId,
    updates: UiSliceRef<UiBindingUpdate>,
    arena: &[u8],
) -> Result<UiCommandResultValue, UiCommandError> {
    let updates = arena_slice(arena, updates).ok_or(UiCommandError::TransactionRejected)?;
    let Some(first) = updates.first() else {
        return Ok(UiCommandResultValue::none());
    };
    let canvas = binding_owner(store, document_instance, first.binding)?;
    let mut writes = Vec::with_capacity(updates.len());
    for update in &updates {
        writes.push(UiBindingWrite {
            binding: update.binding,
            value: binding_value(update.value, arena)
                .map_err(|_| UiCommandError::TransactionRejected)?,
        });
    }
    let state = store
        .get_mut(canvas)
        .ok_or(UiCommandError::UnknownElement)?;
    apply_presentation_bindings(state, &writes).map(|_| UiCommandResultValue::none())
}

/// The mounted key an optional wire key names.
fn optional_key(
    key: UiOptionCollectionKey,
    arena: &[u8],
) -> Result<Option<UiSelectionKey>, UiCommandError> {
    key.get().map(|key| selection_key(key, arena)).transpose()
}

/// The mounted keys a wire key list names.
fn decode_keys(
    keys: UiSliceRef<UiCollectionKey>,
    arena: &[u8],
) -> Result<Vec<UiSelectionKey>, UiCommandError> {
    arena_slice(arena, keys)
        .ok_or(UiCommandError::WrongValueKind)?
        .into_iter()
        .map(|key| selection_key(key, arena))
        .collect()
}

/// A write's result: whether it changed anything is not what the command asked,
/// so the result carries nothing.
fn changed(outcome: Result<bool, UiCommandError>) -> Result<UiCommandResultValue, UiCommandError> {
    outcome.map(|_| UiCommandResultValue::none())
}

fn boolean_value(
    outcome: Result<bool, UiCommandError>,
) -> Result<UiCommandResultValue, UiCommandError> {
    outcome.map(|value| UiCommandResultValue::new(UiCommandResultValueData::Boolean(value.into())))
}

fn number_value(
    outcome: Result<f64, UiCommandError>,
) -> Result<UiCommandResultValue, UiCommandError> {
    outcome.map(|value| value_result(UiValue::number(value)))
}

fn text_value(
    outcome: Result<String, UiCommandError>,
    out: &mut UiMessageArena,
) -> Result<UiCommandResultValue, UiCommandError> {
    outcome.map(|text| value_result(UiValue::text(out.push_str(&text))))
}

fn index_value(
    outcome: Result<Option<i64>, UiCommandError>,
) -> Result<UiCommandResultValue, UiCommandError> {
    outcome.map(|index| value_result(index.map_or_else(UiValue::none, UiValue::integer)))
}

fn key_value(
    outcome: Result<Option<UiSelectionKey>, UiCommandError>,
    out: &mut UiMessageArena,
) -> Result<UiCommandResultValue, UiCommandError> {
    outcome.map(|key| {
        value_result(key.map_or_else(UiValue::none, |key| {
            UiValue::new(UiValueData::CollectionKey(collection_key(&key, out)))
        }))
    })
}

fn keys_value(
    outcome: Result<Vec<UiSelectionKey>, UiCommandError>,
    out: &mut UiMessageArena,
) -> Result<UiCommandResultValue, UiCommandError> {
    outcome.map(|keys| {
        let keys: Vec<UiCollectionKey> = keys.iter().map(|key| collection_key(key, out)).collect();
        value_result(UiValue::new(UiValueData::CollectionKeys(
            out.push_slice(&keys),
        )))
    })
}

fn rect_value(
    outcome: Result<UiElementRect, UiCommandError>,
) -> Result<UiCommandResultValue, UiCommandError> {
    outcome.map(|rect| UiCommandResultValue::new(UiCommandResultValueData::Rect(rect)))
}

fn hit_value(
    outcome: Result<UiHitTestResult, UiCommandError>,
) -> Result<UiCommandResultValue, UiCommandError> {
    outcome.map(|hit| UiCommandResultValue::new(UiCommandResultValueData::HitTest(hit)))
}

fn value_result(value: UiValue) -> UiCommandResultValue {
    UiCommandResultValue::new(UiCommandResultValueData::Value(value))
}
