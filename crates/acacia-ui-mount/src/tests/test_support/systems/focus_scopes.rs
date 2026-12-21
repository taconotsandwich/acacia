// Who holds the keys. Focus is one element per window rather than one per
// canvas, what may hold it is authored, and a scope written `modal` keeps it
// inside itself until it goes away -- handing it back where it took it from.

/// The element `canvas` currently holds focus on.
pub fn focused(world: &World, canvas: acacia_core::Entity) -> Option<acacia_core::Entity> {
    world
        .resource::<UIDocumentStore>()
        .get(canvas)
        .and_then(|state| state.focused_node)
}
