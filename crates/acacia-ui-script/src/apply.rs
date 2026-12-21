//! Applying one frame's queued presentation commands.
//!
//! Every command in the queue is answered, in the order it was written, with
//! exactly one [`UICommandResult`] carrying the identity the queue gave it. A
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
use acacia_events::{entity_to_u64, u64_to_entity};
use std::sync::Arc;

use acacia_ui_api::{
    UIBindingId, UIBindingReadback, UIBindingUpdate, UICommandError, UICommandListener, UICommandResult,
    UICommandResultValue, UICommandResultValueData, UIDocumentInstanceId, UIFocusDirection, UIListenerCallback,
    UIPresentationCommand, UIPresentationCommandData, UIPresentationHit, UIPropertyId, UISliceRef, UIValue,
};
use acacia_window::WindowId;

use super::arena::{UIMessageArena, arena_slice};
use super::collection::{apply_collection_diff, replace_collection};
use super::value::{arena_text, binding_value, selection_key, wire_value};
use acacia_ui_mount::action_events::UIActionSink;
use acacia_ui_mount::mounted::{MountedUIInstance, UIDocumentStore, UIHandleRefusal};
pub(super) use acacia_ui_mount::presentation::element_owner as owner;
use acacia_ui_mount::presentation::{
    UIBindingWrite, apply_presentation_bindings, clear_presentation_focus, move_presentation_focus,
    presentation_binding, presentation_hit_test_window, set_presentation_binding, set_presentation_class,
    try_presentation_close_popup, try_presentation_focus, try_presentation_open_modal, try_presentation_open_popup,
    try_presentation_scroll_into_view,
};

/// Apply `commands` and answer one result per command, in the same order.
///
/// `order` is each window's canvases in the order routing visits them, as
/// `routing_order` read it before `store` was borrowed. `arena` holds the
/// bytes the commands' references name; anything a result carries that is not
/// fixed-size is written into `out`, which is the arena the published snapshot
/// will own. `callbacks` turns an `AddEventListener`'s `callback` value into
/// the callable its slot owns; a caller that can hold none answers `None`, and
/// the listener is refused.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_commands(
    world: &mut World,
    store: &mut UIDocumentStore,
    stream: Option<&mut UIActionSink<'_>>,
    order: &[(WindowId, Vec<Entity>)],
    commands: &[UIPresentationCommand],
    arena: &[u8],
    out: &mut UIMessageArena,
    callbacks: &mut dyn FnMut(u64) -> Option<Arc<dyn UIListenerCallback>>,
) -> Vec<UICommandResult> {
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
            Ok(data) => apply_one(world, store, stream.as_deref_mut(), order, arena, out, callbacks, data),
            Err(_) => Err(UICommandError::WrongValueKind),
        };
        results.push(match outcome {
            Ok(value) => UICommandResult::served(id, value),
            Err(error) => UICommandResult::refused(id, error),
        });
    }
    // A collection edit can prune selection before a later command selects
    // its replacement. Publish the committed selection once, so consumers
    // do not turn that intermediate empty selection into an authoring action.
    for (&canvas, state) in store.iter_mut() {
        acacia_ui_mount::systems::selection_actions::flush(
            world,
            state,
            stream.as_deref_mut(),
            canvas,
            acacia_ui_api::UIActionModifiers::EMPTY,
        );
    }
    results
}

/// Whether `command` reads geometry, which only the frame's layout answers.
///
/// Such a read is held until layout has settled, so it answers with the box
/// the frame lays the element out at, on the frame its document mounts too,
/// rather than with the box the frame started from.
pub(super) fn reads_layout(command: &UIPresentationCommand) -> bool {
    match command.data() {
        Ok(UIPresentationCommandData::ReadControlProperty(args)) => args.property == UIPropertyId::RECT,
        Ok(UIPresentationCommandData::HitTestWindow(_)) => true,
        _ => false,
    }
}

/// Apply one decoded command.
///
/// Each arm is one call: the work of a command lives in the helper it names, so
/// this stays a routing table between the closed command set and the
/// presentation surface rather than a place where behaviour accumulates.
#[allow(clippy::too_many_arguments)]
fn apply_one(
    world: &mut World,
    store: &mut UIDocumentStore,
    stream: Option<&mut UIActionSink<'_>>,
    order: &[(WindowId, Vec<Entity>)],
    arena: &[u8],
    out: &mut UIMessageArena,
    callbacks: &mut dyn FnMut(u64) -> Option<Arc<dyn UIListenerCallback>>,
    data: UIPresentationCommandData,
) -> Result<UICommandResultValue, UICommandError> {
    use UIPresentationCommandData as Command;
    match data {
        Command::ReadControlProperty(args) => {
            property::get(world, store, u64_to_entity(args.element), args.property, out)
        }
        Command::WriteControlProperty(args) => changed(property::set(
            world,
            store,
            stream,
            u64_to_entity(args.element),
            args.property,
            &args.value,
            arena,
        )),
        Command::ClearControlProperty(args) => changed(property::clear(
            world,
            store,
            u64_to_entity(args.element),
            args.property,
        )),
        Command::TryFocusCollectionItem(args) => collection_focus::focus(world, store, stream, args, arena),
        Command::TryReplaceSelection(args) => text_selection::replace(world, store, stream, args, arena),
        Command::TryGetTreeExpanded(args) => {
            let element = u64_to_entity(args.element);
            boolean_value(read(world, store, element, |world, state| {
                super::tree::expanded(world, state, args, arena)
            }))
        }
        Command::TrySetTreeExpanded(args) => {
            let element = u64_to_entity(args.element);
            changed(write(world, store, element, |world, state| {
                super::tree::set_expanded(world, state, args, arena)
            }))
        }
        Command::ReplaceDrawList(args) => {
            let element = u64_to_entity(args.element);
            changed(write(world, store, element, |world, state| {
                super::draw::replace(world, state, args, arena)
            }))
        }
        Command::TryGetDocumentInstance(_)
        | Command::TryFindElement(_)
        | Command::TryFindCollectionItem(_)
        | Command::TryGetCollectionCount(_)
        | Command::ResolveState(_) => super::query::apply(world, store, arena, data),
        Command::FindAll(args) => super::query::find_all(world, store, arena, out, args),
        Command::TryGetState(args) => {
            let element = u64_to_entity(args.element);
            boolean_value(read(world, store, element, |world, state| {
                state.custom_state(world, element, args.state).map_err(refusal)
            }))
        }
        Command::TrySetState(args) => {
            let element = u64_to_entity(args.element);
            changed(write(world, store, element, |world, state| {
                state
                    .write_custom_state(world, element, args.state, args.enabled.get())
                    .map_err(refusal)
            }))
        }
        Command::TrySetClass(args) => {
            let element = u64_to_entity(args.element);
            changed(write(world, store, element, |world, state| {
                set_presentation_class(
                    world,
                    state,
                    element,
                    arena_text(arena, args.class)?,
                    args.enabled.get(),
                )
            }))
        }
        Command::TryFocus(args) => focus_element(world, store, stream, u64_to_entity(args.element)),
        Command::ClearFocus(args) => clear_window_focus(world, store, stream, window_canvases(order, args.window)),
        Command::MoveFocus(args) => move_window_focus(
            world,
            store,
            stream,
            window_canvases(order, args.window),
            args.direction,
        ),
        Command::TrySetBinding(args) => {
            set_binding(world, store, args.document_instance, args.binding, args.value, arena)
        }
        Command::TryGetBinding(args) => get_binding(store, args.document_instance, args.binding, out),
        Command::ApplyBindings(args) => apply_binding_batch(world, store, args.document_instance, args.updates, arena),
        Command::HitTestWindow(args) => hit_value(hit_test(world, store, args.window, [args.window_x, args.window_y])),
        Command::TryOpenPopup(args) => open_popup(
            world,
            store,
            stream,
            u64_to_entity(args.popup),
            (args.anchor != 0).then(|| u64_to_entity(args.anchor)),
        ),
        Command::TryOpenModal(args) => open_modal(
            world,
            store,
            stream,
            u64_to_entity(args.popup),
            (args.anchor != 0).then(|| u64_to_entity(args.anchor)),
        ),
        Command::TryClosePopup(args) => close_popup(world, store, stream, u64_to_entity(args.element)),
        Command::ReplaceCollection(args) => replace_collection(
            world,
            store,
            args.document_instance,
            args.collection,
            args.records,
            arena,
        ),
        Command::ApplyCollectionDiff(args) => apply_collection_diff(
            world,
            store,
            args.document_instance,
            args.collection,
            args.changes,
            arena,
        ),
        Command::AddEventListener(args) => add_event_listener(world, store, arena, args, callbacks),
        Command::RemoveEventListener(args) => {
            let element = u64_to_entity(args.element);
            boolean_value(write(world, store, element, |world, state| {
                state.resolve(world, element)?;
                Ok(state.remove_event_listener(world, element, args.listener))
            }))
        }
        Command::TryScrollIntoView(args) => {
            let element = u64_to_entity(args.element);
            let canvas = owner(world, store, element)?;
            let state = store.get_mut(canvas).ok_or(UICommandError::UnknownElement)?;
            changed(try_presentation_scroll_into_view(
                world,
                state,
                stream,
                canvas,
                element,
                args.block,
                args.inline,
            ))
        }
    }
}

/// A mounted-layer refusal, in the closed command terms.
fn refusal(handle: UIHandleRefusal) -> UICommandError {
    handle.into()
}

/// Read one facet of the instance that owns `element`.
fn read<T>(
    world: &World,
    store: &UIDocumentStore,
    element: Entity,
    read: impl FnOnce(&World, &MountedUIInstance) -> Result<T, UICommandError>,
) -> Result<T, UICommandError> {
    let canvas = owner(world, store, element)?;
    let state = store.get(canvas).ok_or(UICommandError::UnknownElement)?;
    read(world, state)
}

/// Put a listener on the element `args` names, its callable resolved from
/// `args.callback` only once the element and event are known to take it: from
/// then on the slot owns the callable, so the add cannot fail after it.
fn add_event_listener(
    world: &mut World,
    store: &mut UIDocumentStore,
    arena: &[u8],
    args: UICommandListener,
    callbacks: &mut dyn FnMut(u64) -> Option<Arc<dyn UIListenerCallback>>,
) -> Result<UICommandResultValue, UICommandError> {
    let event_type = arena_text(arena, args.event_type)?;
    if !acacia_ui_api::is_dom_event_name(event_type) {
        return Err(UICommandError::TransactionRejected);
    }
    let element = u64_to_entity(args.element);
    write(world, store, element, |world, state| {
        state.resolve(world, element)?;
        let callback = callbacks(args.callback).ok_or(UICommandError::TransactionRejected)?;
        state
            .add_event_listener(world, element, event_type, args.options, callback)
            .map(|listener| UICommandResultValue::new(UICommandResultValueData::Listener(listener)))
    })
}

/// Write one facet of the instance that owns `element`.
fn write<T>(
    world: &mut World,
    store: &mut UIDocumentStore,
    element: Entity,
    write: impl FnOnce(&mut World, &mut MountedUIInstance) -> Result<T, UICommandError>,
) -> Result<T, UICommandError> {
    let canvas = owner(world, store, element)?;
    let state = store.get_mut(canvas).ok_or(UICommandError::UnknownElement)?;
    write(world, state)
}

/// The canvases `window` holds in `order`, topmost first.
///
/// This is the order the pointer meets them in, a canvas mounted at an element
/// just ahead of the host it is drawn in, so a window command reaches the same
/// canvas a click on that window would.
fn window_canvases(order: &[(WindowId, Vec<Entity>)], window: u64) -> &[Entity] {
    order
        .iter()
        .find(|(routed, _)| routed.0 == window)
        .map_or(&[], |(_, canvases)| canvases)
}

/// Focus the element, publishing the focus change on the stream.
fn focus_element(
    world: &mut World,
    store: &mut UIDocumentStore,
    stream: Option<&mut UIActionSink<'_>>,
    element: Entity,
) -> Result<UICommandResultValue, UICommandError> {
    let canvas = owner(world, store, element)?;
    let state = store.get_mut(canvas).ok_or(UICommandError::UnknownElement)?;
    try_presentation_focus(world, state, stream, canvas, element).map(|_| UICommandResultValue::none())
}

/// Open a popup, publishing the open on the stream.
fn open_popup(
    world: &mut World,
    store: &mut UIDocumentStore,
    stream: Option<&mut UIActionSink<'_>>,
    element: Entity,
    anchor: Option<Entity>,
) -> Result<UICommandResultValue, UICommandError> {
    let canvas = owner(world, store, element)?;
    let state = store.get_mut(canvas).ok_or(UICommandError::UnknownElement)?;
    try_presentation_open_popup(world, state, stream, canvas, element, anchor).map(|_| UICommandResultValue::none())
}

/// Open a popup modally, publishing the open on the stream.
fn open_modal(
    world: &mut World,
    store: &mut UIDocumentStore,
    stream: Option<&mut UIActionSink<'_>>,
    element: Entity,
    anchor: Option<Entity>,
) -> Result<UICommandResultValue, UICommandError> {
    let canvas = owner(world, store, element)?;
    let state = store.get_mut(canvas).ok_or(UICommandError::UnknownElement)?;
    try_presentation_open_modal(world, state, stream, canvas, element, anchor).map(|_| UICommandResultValue::none())
}

/// Close a popup and everything it opened, publishing each close on the stream.
fn close_popup(
    world: &mut World,
    store: &mut UIDocumentStore,
    stream: Option<&mut UIActionSink<'_>>,
    element: Entity,
) -> Result<UICommandResultValue, UICommandError> {
    let canvas = owner(world, store, element)?;
    let state = store.get_mut(canvas).ok_or(UICommandError::UnknownElement)?;
    try_presentation_close_popup(world, state, stream, canvas, element).map(|_| UICommandResultValue::none())
}

/// Clear focus on each of a window's `canvases`.
///
/// A window holds its canvases together: focus is seated on one of them, and
/// clearing the window's focus is clearing it wherever it sits.
fn clear_window_focus(
    world: &mut World,
    store: &mut UIDocumentStore,
    stream: Option<&mut UIActionSink<'_>>,
    canvases: &[Entity],
) -> Result<UICommandResultValue, UICommandError> {
    if canvases.is_empty() {
        return Err(UICommandError::UnknownElement);
    }
    let mut stream = stream;
    for &canvas in canvases {
        if let Some(state) = store.get_mut(canvas) {
            clear_presentation_focus(world, state, stream.as_deref_mut(), canvas);
        }
    }
    Ok(UICommandResultValue::none())
}

/// Move focus on the first of a window's `canvases`, topmost first, that has
/// somewhere to move it to, answering the element that now holds it.
fn move_window_focus(
    world: &mut World,
    store: &mut UIDocumentStore,
    stream: Option<&mut UIActionSink<'_>>,
    canvases: &[Entity],
    direction: UIFocusDirection,
) -> Result<UICommandResultValue, UICommandError> {
    if canvases.is_empty() {
        return Err(UICommandError::UnknownElement);
    }
    let mut stream = stream;
    for &canvas in canvases {
        let Some(state) = store.get_mut(canvas) else {
            continue;
        };
        if let Some(element) = move_presentation_focus(world, state, stream.as_deref_mut(), canvas, direction) {
            return Ok(UICommandResultValue::new(UICommandResultValueData::Element(
                entity_to_u64(element),
            )));
        }
    }
    Ok(UICommandResultValue::none())
}

/// What a press at a point on a window lands on, the way input lands it.
///
/// A point that lands on nothing is an answer about the window rather than a
/// refusal; a window holding no canvas is refused.
fn hit_test(
    world: &World,
    store: &UIDocumentStore,
    window: u64,
    position: [f32; 2],
) -> Result<UIPresentationHit, UICommandError> {
    presentation_hit_test_window(world, store, WindowId(window), position).ok_or(UICommandError::UnknownElement)
}

/// The explicitly requested mounted document, if it declares `binding`.
fn binding_owner(
    store: &UIDocumentStore,
    document_instance: UIDocumentInstanceId,
    binding: UIBindingId,
) -> Result<Entity, UICommandError> {
    store
        .iter()
        .find(|(_, state)| state.document_instance() == document_instance && state.binding_slot(binding).is_some())
        .map(|(&canvas, _)| canvas)
        .ok_or(UICommandError::UnknownElement)
}

/// Write one binding slot.
fn set_binding(
    world: &mut World,
    store: &mut UIDocumentStore,
    document_instance: UIDocumentInstanceId,
    binding: UIBindingId,
    value: UIValue,
    arena: &[u8],
) -> Result<UICommandResultValue, UICommandError> {
    let canvas = binding_owner(store, document_instance, binding)?;
    let value = binding_value(value, arena)?;
    let state = store.get_mut(canvas).ok_or(UICommandError::UnknownElement)?;
    set_presentation_binding(world, state, binding, value).map(|_| UICommandResultValue::none())
}

/// Read what one binding slot holds.
fn get_binding(
    store: &UIDocumentStore,
    document_instance: UIDocumentInstanceId,
    binding: UIBindingId,
    out: &mut UIMessageArena,
) -> Result<UICommandResultValue, UICommandError> {
    let canvas = binding_owner(store, document_instance, binding)?;
    let state = store.get(canvas).ok_or(UICommandError::UnknownElement)?;
    let held = presentation_binding(state, binding)?;
    let value = held.map_or_else(UIValue::none, |value| wire_value(&value, out));
    Ok(UICommandResultValue::new(UICommandResultValueData::Binding(
        UIBindingReadback { binding, value },
    )))
}

/// Write many binding slots as one transaction.
///
/// A batch that cannot be decoded is rejected as a whole, in the same terms a
/// batch the presentation surface refuses is rejected: nothing is applied and
/// the caller is told that nothing was.
fn apply_binding_batch(
    world: &mut World,
    store: &mut UIDocumentStore,
    document_instance: UIDocumentInstanceId,
    updates: UISliceRef<UIBindingUpdate>,
    arena: &[u8],
) -> Result<UICommandResultValue, UICommandError> {
    let updates = arena_slice(arena, updates).ok_or(UICommandError::TransactionRejected)?;
    let Some(first) = updates.first() else {
        return Ok(UICommandResultValue::none());
    };
    let canvas = binding_owner(store, document_instance, first.binding)?;
    let mut writes = Vec::with_capacity(updates.len());
    for update in &updates {
        writes.push(UIBindingWrite {
            binding: update.binding,
            value: binding_value(update.value, arena).map_err(|_| UICommandError::TransactionRejected)?,
        });
    }
    let state = store.get_mut(canvas).ok_or(UICommandError::UnknownElement)?;
    apply_presentation_bindings(world, state, &writes).map(|_| UICommandResultValue::none())
}

/// A write's result: whether it changed anything is not what the command asked,
/// so the result carries nothing.
fn changed(outcome: Result<bool, UICommandError>) -> Result<UICommandResultValue, UICommandError> {
    outcome.map(|_| UICommandResultValue::none())
}

fn boolean_value(outcome: Result<bool, UICommandError>) -> Result<UICommandResultValue, UICommandError> {
    outcome.map(|value| UICommandResultValue::new(UICommandResultValueData::Boolean(value.into())))
}

fn hit_value(outcome: Result<UIPresentationHit, UICommandError>) -> Result<UICommandResultValue, UICommandError> {
    outcome.map(|hit| UICommandResultValue::new(UICommandResultValueData::HitTest(hit)))
}
