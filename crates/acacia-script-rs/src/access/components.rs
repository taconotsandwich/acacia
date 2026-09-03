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
/// # `T` is the caller's claim
///
/// `id` names a column by the host's own registration, not by
/// `TypeId::of::<T>()`, so the row is reinterpreted as a `T` on the caller's
/// word. That word is the workspace-wide layout agreement the script context
/// documents: `id` is the column the host registered under `T`'s name, host and
/// plugin are one workspace built with one toolchain, and so the column stores
/// exactly `T`. Callers outside that agreement must not use this.
pub fn read_component<'w, T: 'static>(
    world: WorldAccess<'w>,
    node: Entity,
    id: ComponentTypeId,
) -> Option<Borrow<'w, T>> {
    Some(world.component_row_by_id(node, id)?.project(cast_row::<T>))
}

/// Reinterpret one borrowed row as a `T`, at the borrow's own lifetime.
fn cast_row<'a, T: 'static>(slot: ComponentSlot<'a>) -> &'a T {
    // SAFETY: the slot addresses a live row of a column storing `T` (the
    // caller's layout claim, see above) and is backed by that column's live
    // read guard, which the returned reference's lifetime is tied to.
    unsafe { &*slot.as_ptr().cast::<T>() }
}
