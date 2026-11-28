use super::*;

pub(super) fn focus(
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionStream>,
    args: acacia_ui_api::UiCommandCollectionFocus,
    arena: &[u8],
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvas = owner(store, args.element)?;
    let key = selection_key(args.key, arena)?;
    let local_id = arena_text(arena, args.local_id)?;
    let state = store
        .get_mut(canvas)
        .ok_or(UiCommandError::UnknownElement)?;
    acacia_ui_mount::try_presentation_collection_focus(
        state,
        stream,
        canvas,
        args.element,
        &key,
        local_id,
    )
    .map(|element| UiCommandResultValue::new(UiCommandResultValueData::Element(element)))
}
