use super::{
    apply::apply_commands,
    arena::{UIMessageArena, arena_slice},
};
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::World;
use acacia_events::EngineEventQueue;
use acacia_ui_api::{
    AbiDecodeError, AbiType, UICommandResult, UICommandResultValue, UICommandResultValueData, UIDirectResult,
    UIElementId, UIListenerCallback, UIListenerHostKind, UIListenerId, UIListenerOptions, UIMessage, UIMessageRootKind,
    UIMessageWriter, UIPropertyValue, UIPropertyValueData, UISliceRef, UITextRange,
};
use acacia_ui_mount::{
    UIDocumentStore,
    action_events::{UIActionSink, rewrite_key, rewrite_keys, rewrite_str, rewrite_value},
    presentation::element_owner,
    systems::mount::routing_order,
};

/// Whether `element` is a live element mounted on `canvas`.
pub fn canvas_owns_element(world: &World, canvas: Entity, element: UIElementId) -> bool {
    world
        .get_resource::<UIDocumentStore>()
        .is_some_and(|store| store.contains(canvas) && element_owner(world, &store, element) == Ok(canvas))
}

/// Whether `listener` is a listener slot on `element` of the instance mounted on `canvas`.
pub fn canvas_owns_listener(world: &World, canvas: Entity, element: UIElementId, listener: UIListenerId) -> bool {
    UIDocumentStore::owns_listener(world, canvas, element, listener)
}

/// Install a UI listener on `element` of `canvas` using shared [`World`] access.
pub fn add_canvas_event_listener(
    world: &World,
    canvas: Entity,
    element: UIElementId,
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

/// Remove `listener` from `element` of `canvas` using shared [`World`] access.
pub fn remove_canvas_event_listener(
    world: &World,
    canvas: Entity,
    element: UIElementId,
    listener: UIListenerId,
) -> bool {
    let Some(store) = world.get_resource::<UIDocumentStore>() else {
        return false;
    };
    let Some(state) = store.get(canvas) else {
        return false;
    };
    state.remove_event_listener_in_world(world, element, listener)
}

/// Remove every listener `owner` owns on every canvas, or only those of its
/// `instance`, releasing their callables. A host calls this when what owns
/// the callables goes: a script instance detaching, or managed play ending.
pub fn remove_listeners_of(world: &mut World, owner: UIListenerHostKind, instance: Option<u64>) {
    UIDocumentStore::remove_listeners_of(world, owner, instance);
}

/// Execute one validated batch exactly once and return its owned canonical result message.
///
/// `callbacks` turns each `AddEventListener`'s `callback` value into the
/// callable its listener slot owns. It is called only for a listener the
/// batch is about to install, so a value it turns into a callable belongs to
/// the slot; a value it answers `None` for is refused and stays the caller's.
pub fn execute_presentation_message(
    world: &mut World,
    input: &[u8],
    callbacks: &mut dyn FnMut(u64) -> Option<Arc<dyn UIListenerCallback>>,
) -> Result<Vec<u8>, AbiDecodeError> {
    let (results, arena) = execute(world, input, callbacks)?;
    direct_result(results, &arena)
}

/// Apply batches another thread recorded against this world's canvases, oldest
/// first, as if they had been executed here.
///
/// The thread that recorded them was told each write was taken, because it
/// could not see the world that decides. What this world refuses is therefore
/// reported here, where it is decided, rather than lost: a refused command is
/// logged with its identity and its error, and a batch that does not decode
/// is logged and skipped. A listener recorded there names no callable this
/// world holds, so it is refused.
pub fn apply_presentation_messages(world: &mut World, messages: &[Vec<u8>]) {
    for message in messages {
        match execute(world, message, &mut |_| None) {
            Ok((results, _)) => {
                for result in results {
                    if let Some(error) = result.error.get() {
                        tracing::warn!(
                            command = result.command.value(),
                            ?error,
                            "a presentation command recorded on another thread was refused"
                        );
                    }
                }
            }
            Err(error) => tracing::warn!(
                %error,
                "a presentation batch recorded on another thread does not decode"
            ),
        }
    }
}

pub(super) fn with_optional_queue<R>(
    world: &mut World,
    f: impl FnOnce(&mut World, Option<&mut EngineEventQueue>) -> R,
) -> R {
    if world.resources().contains::<EngineEventQueue>() {
        world
            .resource_scope::<EngineEventQueue, _>(|world, queue| f(world, Some(queue)))
            .expect("EngineEventQueue presence checked before resource_scope")
    } else {
        f(world, None)
    }
}

/// Apply one batch to `world`, answering one result per command and the arena
/// those results name.
fn execute(
    world: &mut World,
    input: &[u8],
    callbacks: &mut dyn FnMut(u64) -> Option<Arc<dyn UIListenerCallback>>,
) -> Result<(Vec<UICommandResult>, UIMessageArena), AbiDecodeError> {
    let message = UIMessage::parse(input)?;
    let commands = message.presentation_commands()?;
    let mut arena = UIMessageArena::new();
    let order = routing_order(world);
    let results = if world.resources().contains::<UIDocumentStore>() {
        world
            .resource_scope::<UIDocumentStore, _>(|world, store| {
                with_optional_queue(world, |world, queue| {
                    let mut actions = queue.map(UIActionSink::new);
                    apply_commands(
                        world,
                        store,
                        actions.as_mut(),
                        &order,
                        &commands,
                        input,
                        &mut arena,
                        callbacks,
                    )
                })
            })
            .expect("UIDocumentStore presence checked before resource_scope")
    } else {
        let mut empty = UIDocumentStore::default();
        with_optional_queue(world, |world, queue| {
            let mut actions = queue.map(UIActionSink::new);
            apply_commands(
                world,
                &mut empty,
                actions.as_mut(),
                &order,
                &commands,
                input,
                &mut arena,
                callbacks,
            )
        })
    };
    Ok((results, arena))
}

/// The `DirectResult` message answering `results`, owning every byte they name.
pub(super) fn direct_result(
    mut results: Vec<UICommandResult>,
    arena: &UIMessageArena,
) -> Result<Vec<u8>, AbiDecodeError> {
    let mut writer = UIMessageWriter::new(UIMessageRootKind::DirectResult);
    for result in &mut results {
        let value = match result.value.data()? {
            UICommandResultValueData::Value(value) => {
                UICommandResultValueData::Value(rewrite_value(value, arena.bytes(), &mut writer)?)
            }
            UICommandResultValueData::Binding(mut binding) => {
                binding.value = rewrite_value(binding.value, arena.bytes(), &mut writer)?;
                UICommandResultValueData::Binding(binding)
            }
            UICommandResultValueData::Property(value) => {
                UICommandResultValueData::Property(rewrite_property(value, arena.bytes(), &mut writer)?)
            }
            UICommandResultValueData::Elements(list) => {
                UICommandResultValueData::Elements(rewrite_list(list, arena.bytes(), &mut writer)?)
            }
            value => value,
        };
        result.value = UICommandResultValue::new(value);
    }
    let results = writer.push_list(&results)?;
    writer.finish(&UIDirectResult { results })
}

/// `value` with everything it names moved out of `arena` and into the message
/// `writer` is building, so the answer owns what it points at.
fn rewrite_property(
    value: UIPropertyValue,
    arena: &[u8],
    writer: &mut UIMessageWriter,
) -> Result<UIPropertyValue, AbiDecodeError> {
    use UIPropertyValueData as P;
    let data = match value.data()? {
        P::String(text) => P::String(rewrite_str(text, arena, writer)?),
        P::CollectionKey(key) => P::CollectionKey(rewrite_key(key, arena, writer)?),
        P::CollectionKeyList(keys) => P::CollectionKeyList(rewrite_keys(keys, arena, writer)?),
        P::Range(range) => P::Range(UITextRange {
            class: rewrite_str(range.class, arena, writer)?,
            ..range
        }),
        P::RangeList(list) => {
            let mut ranges = records(list, arena)?;
            for range in &mut ranges {
                range.class = rewrite_str(range.class, arena, writer)?;
            }
            P::RangeList(writer.push_list(&ranges)?)
        }
        _ => return Ok(value),
    };
    Ok(UIPropertyValue::new(data))
}

/// A list of records that name nothing themselves, moved as it stands.
fn rewrite_list<T: AbiType>(
    list: UISliceRef<T>,
    arena: &[u8],
    writer: &mut UIMessageWriter,
) -> Result<UISliceRef<T>, AbiDecodeError> {
    writer.push_list(&records(list, arena)?)
}

/// The records `list` names in `arena`.
fn records<T: AbiType>(list: UISliceRef<T>, arena: &[u8]) -> Result<Vec<T>, AbiDecodeError> {
    arena_slice(arena, list).ok_or(AbiDecodeError::ArenaOutOfBounds {
        what: "property value list",
        offset: list.offset(),
        len: list.count(),
    })
}
