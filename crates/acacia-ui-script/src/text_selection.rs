use super::*;

pub(super) fn replace(
    store: &mut UiDocumentStore,
    stream: Option<&mut UiActionStream>,
    args: acacia_ui_api::UiCommandTargetText,
    arena: &[u8],
) -> Result<UiCommandResultValue, UiCommandError> {
    let canvas = owner(store, args.element)?;
    let text = arena_text(arena, args.text)?;
    let state = store
        .get_mut(canvas)
        .ok_or(UiCommandError::UnknownElement)?;
    changed(acacia_ui_mount::try_presentation_replace_selection(
        state,
        stream,
        canvas,
        args.element,
        text,
    ))
}
