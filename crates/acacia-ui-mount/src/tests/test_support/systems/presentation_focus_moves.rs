// Moving focus by name. A script asks for the move a key makes, so the two are
// answered from the one order: the pages here are the ones the keys are tested
// against, walked again through the presentation surface.

/// Ask the presentation surface to move focus, the way a script does, and
/// report where it landed.
pub fn move_focus(
    world: &mut World,
    canvas: acacia_core::Entity,
    direction: acacia_ui_api::UIFocusDirection,
) -> Option<acacia_ui_api::UIElementId> {
    let resources = world.resources();
    let mut stream_queue = resources.borrow_mut::<acacia_events::EngineEventQueue>();
    let mut stream = stream_queue.as_deref_mut().map(crate::action_events::UIActionSink::new);
    let mut store = resources
        .borrow_mut::<UIDocumentStore>()
        .expect("the world should hold a document store");
    let state = store.get_mut(canvas).expect("the canvas is mounted");
    crate::move_presentation_focus(state, stream.as_mut(), canvas, direction)
}

/// Walk `directions` through the presentation surface, reporting where focus
/// sat after each one.
pub fn walk_by_name(
    world: &mut World,
    canvas: acacia_core::Entity,
    directions: &[acacia_ui_api::UIFocusDirection],
) -> Vec<Option<u32>> {
    directions
        .iter()
        .map(|&direction| {
            move_focus(world, canvas, direction);
            focused(world, canvas)
        })
        .collect()
}
