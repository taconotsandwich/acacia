//! The typed scoped component accessor a script reaches a component value
//! through - the component twin of [`read_resource`](super::read_resource).

use acacia_ecs::{Borrow, ComponentSlot, ComponentTypeId, Entity, WorldAccess};

/// Shared scoped access to component `id` on `node`, through the world view the
/// caller already holds.
///
/// The returned guard **is** the projection: it keeps the component column's
/// borrow cell read-locked for as long as the caller holds it, and its lifetime
/// is the world view's, so it can neither outlive the access it came from nor
/// sit alongside an overlapping exclusive borrow of that column - that raises
/// the cell's designed `already borrowed` panic instead of aliasing the row.
/// `None` when `node` is dead or carries no `id`.
///
/// The view is *shared* on purpose, which is what makes this equally valid from
/// an exclusive context and inside a declared parallel window: a column hands
/// out its borrows through `&self`, so a concurrent worker holding a different
/// column is never aliased.
///
pub fn read_component<'w, T: 'static>(
    world: WorldAccess<'w>,
    node: Entity,
    id: ComponentTypeId,
) -> Option<Borrow<'w, T>> {
    Some(world.component_row_by_id(node, id)?.project(cast_row::<T>))
}

fn cast_row<'a, T: 'static>(slot: ComponentSlot<'a>) -> &'a T {
    slot.typed::<T>()
        .expect("component column does not store the requested Rust type")
}
