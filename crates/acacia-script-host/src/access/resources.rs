//! The host's script-facing resource allowlist: canonical resource *names*
//! mapped to real host [`TypeId`]s, plus the two typed scoped accessors a
//! script reaches a resource value through. See the parent module's docs for
//! why resources resolve by name.

use alloc::borrow::ToOwned;
use alloc::string::String;
use core::any::TypeId;

use acacia_core::__private::collections::HashMap;

use acacia_ecs::{Borrow, BorrowMut, ResMut, Resource, WorldAccess};

use super::base_type_name;

/// One exposed resource's host-side identity: the real host [`TypeId`] and the
/// host's layout for the type.
///
/// # Layout handshake
///
/// This entry is what a declared `resource_read`/`resource_write` name and a
/// script's `cx.resource::<R>()` both resolve to; the value itself comes back
/// through [`read_resource`] / [`write_resource`], which borrow `R` out of the
/// world under its own identity and hand the caller a guard rather than an
/// address. The registry carries the host's
/// [`size`](Self::size)/[`align`](Self::align) so a name that resolves to a
/// *different* type than the caller's `R` is caught instead of quietly
/// diverging: the layouts are compared where a declaration carries a layout
/// claim (access resolution) and at first runtime touch
/// ([`ResourceIds::resolve`](crate::ctx::ResourceIds)).
#[derive(Clone, Copy, Debug)]
pub struct ResourceAccessor {
    type_id: TypeId,
    size: usize,
    align: usize,
}

impl ResourceAccessor {
    /// The resource's **host** [`TypeId`] - the identity the world's resource map
    /// and every resolved [`Access`](acacia_ecs::Access) are keyed by.
    pub fn type_id(&self) -> TypeId {
        self.type_id
    }

    /// The host's `size_of` for the resource type.
    pub fn size(&self) -> usize {
        self.size
    }

    /// The host's `align_of` for the resource type.
    pub fn align(&self) -> usize {
        self.align
    }
}

/// Shared scoped access to resource `R` through the world view the caller
/// already holds.
///
/// The returned guard **is** the projection: it keeps the resource slot's
/// borrow cell read-locked for as long as the caller holds it, and its lifetime
/// is the world view's, so it can neither outlive the access it came from nor
/// sit alongside an overlapping exclusive borrow - that raises the cell's
/// designed `already borrowed` panic instead of aliasing. `None` when the world
/// holds no `R`.
///
/// The view is *shared* on purpose, which is what makes this equally valid from
/// an exclusive context and inside a declared parallel window: [`Resources`]
/// hands out per-slot borrows through `&self`, so a concurrent worker holding a
/// different resource is never aliased. The borrow goes through
/// [`WorldAccess::resources`] rather than [`WorldAccess::get_resource`] because
/// that one also asserts the *ecs* system-`Access` declaration; a script's
/// declaration is gated one level up, by the context's own designed violation
/// diagnostic.
///
/// [`Resources`]: acacia_ecs::Resources
pub fn read_resource<'w, R: Resource>(world: WorldAccess<'w>) -> Option<Borrow<'w, R>> {
    world.resources().borrow::<R>()
}

/// Exclusive counterpart to [`read_resource`]: the write guard holds the slot
/// for the whole write, so any second projection of that resource - shared or
/// exclusive - raises the cell's designed panic rather than aliasing the one in
/// flight.
pub fn write_resource<'w, R: Resource>(world: WorldAccess<'w>) -> Option<BorrowMut<'w, R>> {
    world.resources().borrow_mut::<R>().map(ResMut::into_inner)
}

/// The canonical script-facing name of resource type `R` (see
/// [`base_type_name`]).
pub fn resource_name<R: ?Sized>() -> &'static str {
    base_type_name::<R>()
}

/// A host-supplied allowlist mapping a resource's canonical *name* to its real
/// host identity ([`ResourceAccessor`]), so both declared
/// `resource_read`/`resource_write` names *and* a script's `cx.resource::<R>()`
/// resolve through one table.
///
/// The engine keys resources by [`TypeId`] alone and has no name registry, so the
/// host builds this from the concrete resource types it chooses to expose to
/// script access (a curated set that grows), registering each with
/// [`register`](Self::register). Resolution rejects any resource name that is not
/// present, which keeps resource access honest: only resources the host can
/// actually name resolve, and to their *real* ids.
#[derive(Default, Clone, Debug)]
pub struct ResourceAccessRegistry {
    by_name: HashMap<String, ResourceAccessor>,
}

impl ResourceAccessRegistry {
    /// An empty registry (no resource names resolve).
    pub fn new() -> Self {
        Self::default()
    }

    /// Expose resource type `R` under its canonical [`resource_name`].
    ///
    /// Everything stored is computed *here*, on the host: the id is
    /// `TypeId::of::<R>()`, so it matches the id the world stores `R` under, and
    /// the layout is the host's `size_of`/`align_of`, which is the half of the
    /// handshake a resolving caller checks its own layout against.
    pub fn register<R: Resource>(&mut self) {
        self.by_name.insert(
            resource_name::<R>().to_owned(),
            ResourceAccessor {
                type_id: TypeId::of::<R>(),
                size: core::mem::size_of::<R>(),
                align: core::mem::align_of::<R>(),
            },
        );
    }

    /// Resolve a resource `name` to its host identity, or `None` if the name is
    /// not in the allowlist.
    pub fn resolve(&self, name: &str) -> Option<ResourceAccessor> {
        self.by_name.get(name).copied()
    }

    /// Number of exposed resource names.
    pub fn len(&self) -> usize {
        self.by_name.len()
    }

    /// Whether no resource names are exposed.
    pub fn is_empty(&self) -> bool {
        self.by_name.is_empty()
    }
}
