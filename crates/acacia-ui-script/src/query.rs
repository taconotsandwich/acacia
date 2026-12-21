use super::arena::UIMessageArena;
use super::value::{arena_text, selection_key};
use acacia_ecs::World;
use acacia_events::{entity_to_u64, u64_to_entity};
use acacia_ui_api::*;
use acacia_ui_mount::mounted::{MountedUIInstance, UIDocumentStore};
pub(super) fn apply(
    world: &World,
    store: &UIDocumentStore,
    arena: &[u8],
    command: UIPresentationCommandData,
) -> Result<UICommandResultValue, UICommandError> {
    use UICommandResultValueData as ResultValue;
    use UIPresentationCommandData as Command;
    let value = match command {
        Command::TryGetDocumentInstance(args) => {
            let state = store
                .get(u64_to_entity(args.canvas))
                .ok_or(UICommandError::UnknownElement)?;
            ResultValue::DocumentInstance(state.document_instance())
        }
        Command::TryFindElement(args) => {
            let state = document(store, args.document_instance)?;
            let id = arena_text(arena, args.authored_id)?;
            ResultValue::Element(entity_to_u64(
                state.element_handle(world, id).ok_or(UICommandError::UnknownElement)?,
            ))
        }
        Command::TryFindCollectionItem(args) => {
            let view = u64_to_entity(args.view);
            let state = store
                .get(super::apply::owner(world, store, view)?)
                .ok_or(UICommandError::UnknownElement)?;
            let key = selection_key(args.key, arena)?;
            let id = arena_text(arena, args.authored_id)?;
            ResultValue::Element(entity_to_u64(
                state
                    .collection_item_handle(world, view, &key, id)
                    .ok_or(UICommandError::UnknownElement)?,
            ))
        }
        Command::TryGetCollectionCount(args) => {
            let state = document(store, args.document_instance)?;
            let records = acacia_ui_mount::presentation_collection(state, args.collection)?;
            ResultValue::Value(UIValue::integer(records.len() as i64))
        }
        Command::ResolveState(args) => return resolve_state(arena, args),
        _ => return Err(UICommandError::WrongValueKind),
    };
    Ok(UICommandResultValue::new(value))
}

/// Every authored element of one document the selector list in `args`
/// matches, in document order. A selector that matches nothing answers an
/// empty list; a source that is not a selector list is refused.
pub(super) fn find_all(
    world: &World,
    store: &UIDocumentStore,
    arena: &[u8],
    out: &mut UIMessageArena,
    args: UICommandFindAll,
) -> Result<UICommandResultValue, UICommandError> {
    let state = document(store, args.document_instance)?;
    let selector = arena_text(arena, args.selector)?;
    let nodes = state
        .find_all_selector(world, selector)
        .ok_or(UICommandError::WrongValueKind)?;
    let elements: Vec<u64> = nodes.into_iter().map(entity_to_u64).collect();
    Ok(UICommandResultValue::new(UICommandResultValueData::Elements(
        out.push_slice(&elements),
    )))
}

fn document(store: &UIDocumentStore, instance: UIDocumentInstanceId) -> Result<&MountedUIInstance, UICommandError> {
    store
        .iter()
        .find(|(_, state)| state.document_instance() == instance)
        .map(|(_, state)| state)
        .ok_or(UICommandError::UnknownElement)
}

/// The custom state `args` names, interned. A state is a name, so resolving
/// one reads no mount and any thread can answer it.
pub(super) fn resolve_state(arena: &[u8], args: UICommandStateName) -> Result<UICommandResultValue, UICommandError> {
    let name = arena_text(arena, args.name)?;
    if name.trim().is_empty() {
        return Err(UICommandError::WrongValueKind);
    }
    Ok(UICommandResultValue::new(UICommandResultValueData::State(
        acacia_ui_style::custom_state::intern_custom_state(name),
    )))
}
