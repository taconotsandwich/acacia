use super::value::{arena_text, selection_key};
use crate::mounted::UiDocumentStore;
use acacia_ui_api::*;
pub(super) fn apply(
    store: &UiDocumentStore,
    arena: &[u8],
    command: UiPresentationCommandData,
) -> Result<UiCommandResultValue, UiCommandError> {
    use UiCommandResultValueData as ResultValue;
    use UiPresentationCommandData as Command;
    let value = match command {
        Command::TryGetDocumentInstance(args) => {
            let state = store
                .get(acacia_core::Entity::new(
                    args.canvas as u32,
                    (args.canvas >> 32) as u32,
                ))
                .ok_or(UiCommandError::UnknownElement)?;
            ResultValue::DocumentInstance(state.document_instance())
        }
        Command::TryFindElement(args) => {
            let state = store
                .iter()
                .find(|(_, state)| state.document_instance() == args.document_instance)
                .map(|(_, state)| state)
                .ok_or(UiCommandError::UnknownElement)?;
            let id = arena_text(arena, args.authored_id)?;
            ResultValue::Element(
                state
                    .element_handle(id)
                    .ok_or(UiCommandError::UnknownElement)?,
            )
        }
        Command::TryFindCollectionItem(args) => {
            let state = store
                .get(super::apply::owner(store, args.view)?)
                .ok_or(UiCommandError::UnknownElement)?;
            let key = selection_key(args.key, arena)?;
            let id = arena_text(arena, args.authored_id)?;
            ResultValue::Element(
                state
                    .collection_item_handle(args.view, &key, id)
                    .ok_or(UiCommandError::UnknownElement)?,
            )
        }
        Command::TryGetCollectionCount(args) => {
            let state = store
                .iter()
                .find(|(_, state)| state.document_instance() == args.document_instance)
                .map(|(_, state)| state)
                .ok_or(UiCommandError::UnknownElement)?;
            let records = crate::presentation_collection(state, args.collection)?;
            ResultValue::Value(UiValue::integer(records.len() as i64))
        }
        Command::ResolveState(args) => return resolve_state(arena, args),
        _ => return Err(UiCommandError::WrongValueKind),
    };
    Ok(UiCommandResultValue::new(value))
}

/// The custom state `args` names, interned. A state is a name, so resolving
/// one reads no mount and any thread can answer it.
pub(super) fn resolve_state(
    arena: &[u8],
    args: UiCommandStateName,
) -> Result<UiCommandResultValue, UiCommandError> {
    let name = arena_text(arena, args.name)?;
    if name.trim().is_empty() {
        return Err(UiCommandError::WrongValueKind);
    }
    Ok(UiCommandResultValue::new(UiCommandResultValueData::State(
        acacia_ui_style::custom_state::intern_custom_state(name),
    )))
}
