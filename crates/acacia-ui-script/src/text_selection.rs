use super::*;
pub(super) fn replace(
    world: &mut World,
    store: &mut UIDocumentStore,
    stream: Option<&mut UIActionSink<'_>>,
    args: acacia_ui_api::UICommandTargetText,
    arena: &[u8],
) -> Result<UICommandResultValue, UICommandError> {
    let element = u64_to_entity(args.element);
    let canvas = owner(world, store, element)?;
    let text = arena_text(arena, args.text)?;
    let state = store.get_mut(canvas).ok_or(UICommandError::UnknownElement)?;
    changed(acacia_ui_mount::try_presentation_replace_selection(
        world, state, stream, canvas, element, text,
    ))
}
