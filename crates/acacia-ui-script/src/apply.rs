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
#[path = "property.rs"]
mod property;
#[path = "text_selection.rs"]
mod text_selection;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ui_api::{
    UiBindingId, UiBindingReadback, UiBindingUpdate, UiCommandError, UiCommandResult, UiCommandResultValue,
    UiCommandResultValueData, UiDocumentInstanceId, UiElementId, UiFocusDirection, UiHitTestResult,
    UiPresentationCommand, UiPresentationCommandData, UiPropertyId, UiSliceRef, UiValue,
};

use super::arena::{UiMessageArena, arena_slice};
use super::collection::{apply_collection_diff, replace_collection};
use super::value::{arena_text, binding_value, selection_key, wire_value};
use acacia_ui_mount::action_events::UiActionSink;
use acacia_ui_mount::mounted::{MountedUiInstance, UiDocumentStore, UiHandleRefusal};
pub(super) use acacia_ui_mount::presentation::element_owner as owner;
use acacia_ui_mount::presentation::{
    UiBindingWrite, apply_presentation_bindings, clear_presentation_focus, move_presentation_focus,
    presentation_binding, presentation_hit_test, set_presentation_binding, set_presentation_class,
    try_presentation_close_popup, try_presentation_focus, try_presentation_open_modal, try_presentation_open_popup,
    try_presentation_scroll_into_view,
};

/// Apply `commands` and answer one result per command, in the same order.
///
/// `arena` holds the bytes the commands' references name; anything a result
/// carries that is not fixed-size is written into `out`, which is the arena the
/// published snapshot will own.
pub(super) fn apply_commands(
    world: &World,
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionSink<'_>>,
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
        acacia_ui_mount::systems::selection_actions::flush(
            state,
            stream.as_deref_mut(),
            canvas,
            acacia_ui_api::UiActionModifiers::EMPTY,
        );
    }
    results
}

/// Whether `command` reads geometry, which only the frame's layout answers.
///
/// Such a read is held until layout has settled, so it answers with the box
/// the frame lays the element out at, on the frame its document mounts too,
/// rather than with the box the frame started from.
pub(super) fn reads_layout(command: &UiPresentationCommand) -> bool {
    match command.data() {
        Ok(UiPresentationCommandData::TryGet(args)) => args.property == UiPropertyId::RECT,
        Ok(UiPresentationCommandData::HitTestWindow(_)) => true,
        _ => false,
    }
}

/// Apply one decoded command.
///
/// Each arm is one call: the work of a command lives in the helper it names, so
/// this stays a routing table between the closed command set and the
/// presentation surface rather than a place where behaviour accumulates.
fn apply_one(
    world: &World,
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionSink<'_>>,
    arena: &[u8],
    out: &mut UiMessageArena,
    data: UiPresentationCommandData,
) -> Result<UiCommandResultValue, UiCommandError> {
    use UiPresentationCommandData as Command;
    match data {
        Command::TryGet(args) => property::get(world, store, args.element, args.property, out),
        Command::TrySet(args) => changed(property::set(
            store,
            stream,
            args.element,
            args.property,
            &args.value,
            arena,
        )),
        Command::TryClear(args) => changed(property::clear(store, args.element, args.property)),
        Command::TryGetMaterialProperty(args) => {
            property::get_material_property(world, store, args.element, args.property, arena, out)
        }
        Command::TrySetMaterialProperty(args) => changed(property::set_material_property(
            store,
            args.element,
            args.property,
            &args.value,
            arena,
        )),
        Command::TryClearMaterialProperty(args) => changed(property::clear_material_property(
            store,
            args.element,
            args.property,
            arena,
        )),
        Command::TryFocusCollectionItem(args) => collection_focus::focus(store, stream, args, arena),
        Command::TryReplaceSelection(args) => text_selection::replace(store, stream, args, arena),
        Command::TryGetTreeExpanded(args) => boolean_value(read(store, args.element, |state| {
            super::tree::expanded(state, args, arena)
        })),
        Command::TrySetTreeExpanded(args) => changed(write(store, args.element, |state| {
            super::tree::set_expanded(state, args, arena)
        })),
        Command::ReplaceDrawList(args) => changed(write(store, args.element, |state| {
            super::draw::replace(state, args, arena)
        })),
        Command::TryGetDocumentInstance(_)
        | Command::TryFindElement(_)
        | Command::TryFindCollectionItem(_)
        | Command::TryGetCollectionCount(_)
        | Command::ResolveState(_) => super::query::apply(store, arena, data),
        Command::FindAll(args) => super::query::find_all(store, arena, out, args),
        Command::TryGetState(args) => boolean_value(read(store, args.element, |state| {
            state.custom_state(args.element, args.state).map_err(refusal)
        })),
        Command::TrySetState(args) => changed(write(store, args.element, |state| {
            state
                .write_custom_state(args.element, args.state, args.enabled.get())
                .map_err(refusal)
        })),
        Command::TrySetClass(args) => changed(write(store, args.element, |state| {
            set_presentation_class(state, args.element, arena_text(arena, args.class)?, args.enabled.get())
        })),
        Command::TryFocus(args) => focus_element(store, stream, args.element),
        Command::ClearFocus(args) => clear_window_focus(store, stream, args.window),
        Command::MoveFocus(args) => move_window_focus(store, stream, args.window, args.direction),
        Command::TrySetBinding(args) => set_binding(store, args.document_instance, args.binding, args.value, arena),
        Command::TryGetBinding(args) => get_binding(store, args.document_instance, args.binding, out),
        Command::ApplyBindings(args) => apply_binding_batch(store, args.document_instance, args.updates, arena),
        Command::HitTestWindow(args) => hit_value(hit_test(world, store, args.window, [args.window_x, args.window_y])),
        Command::TryOpenPopup(args) => open_popup(store, stream, args.popup, args.anchor.get()),
        Command::TryOpenModal(args) => open_modal(store, stream, args.popup, args.anchor.get()),
        Command::TryClosePopup(args) => close_popup(store, stream, args.element),
        Command::ReplaceCollection(args) => {
            replace_collection(store, args.document_instance, args.collection, args.records, arena)
        }
        Command::ApplyCollectionDiff(args) => {
            apply_collection_diff(store, args.document_instance, args.collection, args.changes, arena)
        }
        Command::TryScrollIntoView(args) => {
            let canvas = owner(store, args.element)?;
            let state = store.get_mut(canvas).ok_or(UiCommandError::UnknownElement)?;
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
    let state = store.get_mut(canvas).ok_or(UiCommandError::UnknownElement)?;
    write(state)
}

/// The canvases mounted on `window`, topmost first.
///
/// This is the order the pointer meets them in: `sort_order` ascending is the
/// order a window draws its canvases, so reversing it puts the canvas drawn
/// over the others first. A window command therefore reaches the same canvas a
/// click on that window would.
fn window_canvases(store: &UiDocumentStore, window: u64) -> Vec<Entity> {
    let mut canvases: Vec<(u8, i16, Entity)> = store
        .iter()
        .filter(|(_, state)| state.target_window.0 == window)
        .map(|(&canvas, state)| (state.sort_layer, state.sort_order, canvas))
        .collect();
    canvases.sort_by(|left, right| right.cmp(left));
    canvases.into_iter().map(|(_, _, canvas)| canvas).collect()
}

/// Focus the element, publishing the focus change on the stream.
fn focus_element(
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionSink<'_>>,
    element: UiElementId,
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvas = owner(store, element)?;
    let state = store.get_mut(canvas).ok_or(UiCommandError::UnknownElement)?;
    try_presentation_focus(state, stream, canvas, element).map(|_| UiCommandResultValue::none())
}

/// Open a popup, publishing the open on the stream.
fn open_popup(
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionSink<'_>>,
    element: UiElementId,
    anchor: Option<UiElementId>,
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvas = owner(store, element)?;
    let state = store.get_mut(canvas).ok_or(UiCommandError::UnknownElement)?;
    try_presentation_open_popup(state, stream, canvas, element, anchor).map(|_| UiCommandResultValue::none())
}

/// Open a popup modally, publishing the open on the stream.
fn open_modal(
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionSink<'_>>,
    element: UiElementId,
    anchor: Option<UiElementId>,
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvas = owner(store, element)?;
    let state = store.get_mut(canvas).ok_or(UiCommandError::UnknownElement)?;
    try_presentation_open_modal(state, stream, canvas, element, anchor).map(|_| UiCommandResultValue::none())
}

/// Close a popup and everything it opened, publishing each close on the stream.
fn close_popup(
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionSink<'_>>,
    element: UiElementId,
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvas = owner(store, element)?;
    let state = store.get_mut(canvas).ok_or(UiCommandError::UnknownElement)?;
    try_presentation_close_popup(state, stream, canvas, element).map(|_| UiCommandResultValue::none())
}

/// Clear focus on every canvas the window holds.
///
/// A window holds its canvases together: focus is seated on one of them, and
/// clearing the window's focus is clearing it wherever it sits.
fn clear_window_focus(
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionSink<'_>>,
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
    stream: Option<&mut UiActionSink<'_>>,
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
        if let Some(element) = move_presentation_focus(state, stream.as_deref_mut(), canvas, direction) {
            return Ok(UiCommandResultValue::new(UiCommandResultValueData::Element(element)));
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
        .find(|(_, state)| state.document_instance() == document_instance && state.binding_slot(binding).is_some())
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
    let state = store.get_mut(canvas).ok_or(UiCommandError::UnknownElement)?;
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
    Ok(UiCommandResultValue::new(UiCommandResultValueData::Binding(
        UiBindingReadback { binding, value },
    )))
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
            value: binding_value(update.value, arena).map_err(|_| UiCommandError::TransactionRejected)?,
        });
    }
    let state = store.get_mut(canvas).ok_or(UiCommandError::UnknownElement)?;
    apply_presentation_bindings(state, &writes).map(|_| UiCommandResultValue::none())
}

/// A write's result: whether it changed anything is not what the command asked,
/// so the result carries nothing.
fn changed(outcome: Result<bool, UiCommandError>) -> Result<UiCommandResultValue, UiCommandError> {
    outcome.map(|_| UiCommandResultValue::none())
}

fn boolean_value(outcome: Result<bool, UiCommandError>) -> Result<UiCommandResultValue, UiCommandError> {
    outcome.map(|value| UiCommandResultValue::new(UiCommandResultValueData::Boolean(value.into())))
}

fn hit_value(outcome: Result<UiHitTestResult, UiCommandError>) -> Result<UiCommandResultValue, UiCommandError> {
    outcome.map(|hit| UiCommandResultValue::new(UiCommandResultValueData::HitTest(hit)))
}
