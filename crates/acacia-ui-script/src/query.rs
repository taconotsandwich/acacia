use super::arena::UiMessageArena;
use super::value::{arena_text, selection_key};
use acacia_ui_api::*;
use acacia_ui_mount::mounted::{MountedUiInstance, UiDocumentStore};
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
            let state = document(store, args.document_instance)?;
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
            let state = document(store, args.document_instance)?;
            let records = acacia_ui_mount::presentation_collection(state, args.collection)?;
            ResultValue::Value(UiValue::integer(records.len() as i64))
        }
        Command::ResolveState(args) => return resolve_state(arena, args),
        _ => return Err(UiCommandError::WrongValueKind),
    };
    Ok(UiCommandResultValue::new(value))
}

/// Every authored element of one document the selector list in `args`
/// matches, in document order. A selector that matches nothing answers an
/// empty list; a source that is not a selector list is refused.
pub(super) fn find_all(
    store: &UiDocumentStore,
    arena: &[u8],
    out: &mut UiMessageArena,
    args: UiCommandFindAll,
) -> Result<UiCommandResultValue, UiCommandError> {
    let state = document(store, args.document_instance)?;
    let selector = arena_text(arena, args.selector)?;
    let nodes = state
        .find_all_selector(selector)
        .ok_or(UiCommandError::WrongValueKind)?;
    let elements: Vec<UiElementId> = nodes.into_iter().map(|node| state.identify(node)).collect();
    Ok(UiCommandResultValue::new(
        UiCommandResultValueData::Elements(out.push_slice(&elements)),
    ))
}

fn document(
    store: &UiDocumentStore,
    instance: UiDocumentInstanceId,
) -> Result<&MountedUiInstance, UiCommandError> {
    store
        .iter()
        .find(|(_, state)| state.document_instance() == instance)
        .map(|(_, state)| state)
        .ok_or(UiCommandError::UnknownElement)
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
