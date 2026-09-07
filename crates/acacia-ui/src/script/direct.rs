use super::{apply::apply_commands, arena::UiMessageArena};
use crate::{UiActionStream, UiDocumentStore};
use acacia_ecs::World;
use acacia_ui_api::{
    AbiError, UiCommandResultValue, UiCommandResultValueData, UiDirectResult, UiMessage,
    UiMessageRootKind, UiMessageWriter,
};

/// Execute one validated batch exactly once and return its owned canonical result message.
pub fn execute_presentation_message(world: &World, input: &[u8]) -> Result<Vec<u8>, AbiError> {
    let message = UiMessage::parse(input)?;
    let commands = message.presentation_commands()?;
    let mut arena = UiMessageArena::new();
    let resources = world.resources();
    let mut store = resources.borrow_mut::<UiDocumentStore>();
    let mut empty = UiDocumentStore::default();
    let mut stream = resources.borrow_mut::<UiActionStream>();
    let mut results = apply_commands(
        world,
        store.as_deref_mut().unwrap_or(&mut empty),
        stream.as_deref_mut(),
        &commands,
        input,
        &mut arena,
    );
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
