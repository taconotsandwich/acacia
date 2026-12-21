use super::*;
pub(super) fn focus(
    world: &mut World,
    store: &mut UIDocumentStore,
    stream: Option<&mut UIActionSink<'_>>,
    args: acacia_ui_api::UICommandCollectionFocus,
    arena: &[u8],
) -> Result<UICommandResultValue, UICommandError> {
    let element = u64_to_entity(args.element);
    let canvas = owner(world, store, element)?;
    let key = selection_key(args.key, arena)?;
    let local_id = arena_text(arena, args.local_id)?;
    let state = store.get_mut(canvas).ok_or(UICommandError::UnknownElement)?;
    acacia_ui_mount::try_presentation_collection_focus(world, state, stream, canvas, element, &key, local_id)
        .map(|element| UICommandResultValue::new(UICommandResultValueData::Element(entity_to_u64(element))))
}
