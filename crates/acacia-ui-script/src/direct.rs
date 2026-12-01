use super::{
    apply::apply_commands,
    arena::{UiMessageArena, arena_slice},
};
use acacia_ecs::World;
use acacia_events::EngineEventQueue;
use acacia_ui_api::{
    AbiError, AbiType, UiClipPath, UiClipPathData, UiClipPolygon, UiCommandResult, UiCommandResultValue,
    UiCommandResultValueData, UiDirectResult, UiFilterList, UiGradient, UiMessage, UiMessageRootKind, UiMessageWriter,
    UiPropertyValue, UiPropertyValueData, UiRange, UiSliceRef, UiTransformList,
};
use acacia_ui_mount::{
    UiDocumentStore,
    action_events::{UiActionSink, rewrite_key, rewrite_keys, rewrite_str, rewrite_value},
};

/// Execute one validated batch exactly once and return its owned canonical result message.
pub fn execute_presentation_message(world: &World, input: &[u8]) -> Result<Vec<u8>, AbiError> {
    let (results, arena) = execute(world, input)?;
    direct_result(results, &arena)
}

/// Apply batches another thread recorded against this world's canvases, oldest
/// first, as if they had been executed here.
///
/// The thread that recorded them was told each write was taken, because it
/// could not see the world that decides. What this world refuses is therefore
/// reported here, where it is decided, rather than lost: a refused command is
/// logged with its identity and its error, and a batch that does not decode
/// is logged and skipped.
pub fn apply_presentation_messages(world: &World, messages: &[Vec<u8>]) {
    for message in messages {
        match execute(world, message) {
            Ok((results, _)) => {
                for result in results {
                    if let Some(error) = result.error.get() {
                        tracing::warn!(
                            command = result.command.get(),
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

/// Apply one batch to `world`, answering one result per command and the arena
/// those results name.
fn execute(world: &World, input: &[u8]) -> Result<(Vec<UiCommandResult>, UiMessageArena), AbiError> {
    let message = UiMessage::parse(input)?;
    let commands = message.presentation_commands()?;
    let mut arena = UiMessageArena::new();
    let resources = world.resources();
    let mut store = resources.borrow_mut::<UiDocumentStore>();
    let mut empty = UiDocumentStore::default();
    let mut queue = resources.borrow_mut::<EngineEventQueue>();
    let mut actions = queue.as_deref_mut().map(UiActionSink::new);
    let results = apply_commands(
        world,
        store.as_deref_mut().unwrap_or(&mut empty),
        actions.as_mut(),
        &commands,
        input,
        &mut arena,
    );
    Ok((results, arena))
}

/// The `DirectResult` message answering `results`, owning every byte they name.
pub(super) fn direct_result(mut results: Vec<UiCommandResult>, arena: &UiMessageArena) -> Result<Vec<u8>, AbiError> {
    let mut writer = UiMessageWriter::new(UiMessageRootKind::DirectResult);
    for result in &mut results {
        let value = match result.value.data()? {
            UiCommandResultValueData::Value(value) => {
                UiCommandResultValueData::Value(rewrite_value(value, arena.bytes(), &mut writer)?)
            }
            UiCommandResultValueData::Binding(mut binding) => {
                binding.value = rewrite_value(binding.value, arena.bytes(), &mut writer)?;
                UiCommandResultValueData::Binding(binding)
            }
            UiCommandResultValueData::Property(value) => {
                UiCommandResultValueData::Property(rewrite_property(value, arena.bytes(), &mut writer)?)
            }
            UiCommandResultValueData::Elements(list) => {
                UiCommandResultValueData::Elements(rewrite_list(list, arena.bytes(), &mut writer)?)
            }
            value => value,
        };
        result.value = UiCommandResultValue::new(value);
    }
    let results = writer.push_list(&results)?;
    writer.finish(&UiDirectResult { results })
}

/// `value` with everything it names moved out of `arena` and into the message
/// `writer` is building, so the answer owns what it points at.
fn rewrite_property(
    value: UiPropertyValue,
    arena: &[u8],
    writer: &mut UiMessageWriter,
) -> Result<UiPropertyValue, AbiError> {
    use UiPropertyValueData as P;
    let data = match value.data()? {
        P::String(text) => P::String(rewrite_str(text, arena, writer)?),
        P::TrackList(list) => P::TrackList(rewrite_list(list, arena, writer)?),
        P::TransformList(list) => P::TransformList(UiTransformList {
            operations: rewrite_list(list.operations, arena, writer)?,
        }),
        P::ShadowList(list) => P::ShadowList(rewrite_list(list, arena, writer)?),
        P::Gradient(gradient) => P::Gradient(UiGradient {
            stops: rewrite_list(gradient.stops, arena, writer)?,
            ..gradient
        }),
        P::ClipPath(clip) => match clip.data()? {
            UiClipPathData::Polygon(polygon) => P::ClipPath(UiClipPath::new(UiClipPathData::Polygon(UiClipPolygon {
                points: rewrite_list(polygon.points, arena, writer)?,
                ..polygon
            }))),
            _ => return Ok(value),
        },
        P::FilterList(list) => P::FilterList(UiFilterList {
            items: rewrite_list(list.items, arena, writer)?,
        }),
        P::TimingFunctionList(list) => P::TimingFunctionList(rewrite_list(list, arena, writer)?),
        P::PropertyIdList(list) => P::PropertyIdList(rewrite_list(list, arena, writer)?),
        P::AnimationNameList(list) => {
            let mut names = records(list, arena)?;
            for name in &mut names {
                *name = rewrite_str(*name, arena, writer)?;
            }
            P::AnimationNameList(writer.push_list(&names)?)
        }
        P::CollectionKey(key) => P::CollectionKey(rewrite_key(key, arena, writer)?),
        P::CollectionKeyList(keys) => P::CollectionKeyList(rewrite_keys(keys, arena, writer)?),
        P::Range(range) => P::Range(UiRange {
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
    Ok(UiPropertyValue::new(data))
}

/// A list of records that name nothing themselves, moved as it stands.
fn rewrite_list<T: AbiType>(
    list: UiSliceRef<T>,
    arena: &[u8],
    writer: &mut UiMessageWriter,
) -> Result<UiSliceRef<T>, AbiError> {
    writer.push_list(&records(list, arena)?)
}

/// The records `list` names in `arena`.
fn records<T: AbiType>(list: UiSliceRef<T>, arena: &[u8]) -> Result<Vec<T>, AbiError> {
    arena_slice(arena, list).ok_or(AbiError::ArenaOutOfBounds {
        what: "property value list",
        offset: list.offset(),
        len: list.count(),
    })
}
