use super::{apply::apply_commands, arena::UiMessageArena};
use crate::{UiActionStream, UiDocumentStore};
use acacia_ecs::World;
use acacia_ui_api::{
    AbiError, UiCommandResult, UiCommandResultValue, UiCommandResultValueData, UiDirectResult,
    UiMessage, UiMessageRootKind, UiMessageWriter,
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
fn execute(
    world: &World,
    input: &[u8],
) -> Result<(Vec<UiCommandResult>, UiMessageArena), AbiError> {
    let message = UiMessage::parse(input)?;
    let commands = message.presentation_commands()?;
    let mut arena = UiMessageArena::new();
    let resources = world.resources();
    let mut store = resources.borrow_mut::<UiDocumentStore>();
    let mut empty = UiDocumentStore::default();
    let mut stream = resources.borrow_mut::<UiActionStream>();
    let results = apply_commands(
        world,
        store.as_deref_mut().unwrap_or(&mut empty),
        stream.as_deref_mut(),
        &commands,
        input,
        &mut arena,
    );
    Ok((results, arena))
}

/// The `DirectResult` message answering `results`, owning every byte they name.
pub(super) fn direct_result(
    mut results: Vec<UiCommandResult>,
    arena: &UiMessageArena,
) -> Result<Vec<u8>, AbiError> {
    let mut writer = UiMessageWriter::new(UiMessageRootKind::DirectResult);
    for result in &mut results {
        let value = match result.value.data()? {
            UiCommandResultValueData::Value(value) => UiCommandResultValueData::Value(
                crate::action_stream::read::rewrite_value(value, arena.bytes(), &mut writer)?,
            ),
            UiCommandResultValueData::Binding(mut binding) => {
                binding.value = crate::action_stream::read::rewrite_value(
                    binding.value,
                    arena.bytes(),
                    &mut writer,
                )?;
                UiCommandResultValueData::Binding(binding)
            }
            value => value,
        };
        result.value = UiCommandResultValue::new(value);
    }
    let results = writer.push_list(&results)?;
    writer.finish(&UiDirectResult { results })
}
