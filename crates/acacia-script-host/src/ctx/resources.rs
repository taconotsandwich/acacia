//! Direct resource access, through the host's resource-name seam.
//!
//! The world keys resources by `core::any::TypeId`, which is process-global only
//! within one compilation graph - so the component-identity landmine applies here
//! too, and these generics go through the same kind of seam
//! ([`ResourceIds`](super::ResourceIds)): the resource's canonical name resolves
//! against the host's allowlist, and only then is the value borrowed out of the
//! world. There are deliberately **no** domain service methods here: input,
//! audio, time and every other engine service is a plain resource reached
//! through these generics.
//!
//! # Scoped, not laundered
//!
//! Each returns the live `BorrowCell` guard, not a reference mapped out of one:
//! the resource's slot stays locked for exactly as long as the caller keeps what
//! it got back, and the guard cannot outlive the context it was taken through.
//! A guard derefs to its resource, so a script reads and writes fields on it as
//! if it were a plain reference; what it cannot do is keep the projection past
//! the borrow that justifies it.
//!
//! # Several at once
//!
//! [`resources_mut`](ScriptCtx::resources_mut) lends a tuple of resources for
//! writing together, each through the same seam and declared gate as
//! [`resource_mut`](ScriptCtx::resource_mut), for a call that writes two
//! engine resources in one step.

use acacia_ecs::{Borrow, BorrowMut, Resource};

use super::ScriptCtx;
use crate::engine::ResourceSetSeal;

impl ScriptCtx<'_> {
    /// Shared access to resource `T`, or `None` if it is not present - or if the
    /// host has not exposed `T` to scripts at all.
    ///
    /// In a declared-access script, `T` must be declared (`resource_read` or the
    /// stronger `resource_write`); otherwise this panics crudely.
    pub fn resource<T: Resource>(&self) -> Option<Borrow<'_, T>> {
        self.resource_ref::<T>()
    }

    /// Exclusive access to resource `T`, or `None` if it is not present - or if
    /// the host has not exposed `T` to scripts at all.
    ///
    /// In a declared-access script, `T` must be declared `resource_write`;
    /// otherwise this panics crudely.
    pub fn resource_mut<T: Resource>(&mut self) -> Option<BorrowMut<'_, T>> {
        self.resource_mut_ref::<T>()
    }

    /// Exclusive access to every resource of the tuple `S`, at once: one
    /// guard per resource, in the tuple's order, each `None` exactly when
    /// [`resource_mut`](Self::resource_mut) of that type would be. So
    /// `resources_mut::<(A, B)>()` hands back `(Option<BorrowMut<A>>,
    /// Option<BorrowMut<B>>)`, and a caller names the resource that is
    /// missing.
    ///
    /// In a declared-access script, each type must be declared
    /// `resource_write`; otherwise this panics crudely. The types must be
    /// distinct: a type named twice panics as a second exclusive borrow of
    /// its slot.
    pub fn resources_mut<S: ResourceSet>(&mut self) -> S::Guards<'_> {
        S::lend(self)
    }
}

/// A tuple of two to four [`Resource`] types that
/// [`ScriptCtx::resources_mut`] lends for writing together.
pub trait ResourceSet: ResourceSetSeal {}

/// Implements [`ResourceSet`] for the tuple of the named type parameters.
macro_rules! resource_set {
    ($($resource:ident),+) => {
        impl<$($resource: Resource),+> ResourceSetSeal for ($($resource,)+) {
            type Guards<'a> = ($(Option<BorrowMut<'a, $resource>>,)+);

            fn lend<'a>(ctx: &'a mut ScriptCtx<'_>) -> Self::Guards<'a> {
                let ctx: &'a ScriptCtx<'_> = ctx;
                ($(ctx.resource_mut_ref::<$resource>(),)+)
            }
        }

        impl<$($resource: Resource),+> ResourceSet for ($($resource,)+) {}
    };
}

resource_set!(A, B);
resource_set!(A, B, C);
resource_set!(A, B, C, D);
