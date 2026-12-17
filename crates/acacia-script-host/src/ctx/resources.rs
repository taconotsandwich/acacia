//! Direct resource access, through the host's resource-name seam.
//!
//! The world keys resources by `core::any::TypeId`, which is process-global only
//! within one compilation graph - so the component-identity landmine applies here
//! too, and these two generics go through the same kind of seam
//! ([`ResourceIds`](super::ResourceIds)): the resource's canonical name resolves
//! against the host's allowlist, and only then is the value borrowed out of the
//! world. There are deliberately **no** domain service methods here: input,
//! audio, time and every other engine service is a plain resource reached
//! through these two generics.
//!
//! # Scoped, not laundered
//!
//! Both return the live `BorrowCell` guard, not a reference mapped out of one:
//! the resource's slot stays locked for exactly as long as the caller keeps what
//! it got back, and the guard cannot outlive the context it was taken through.
//! A guard derefs to its resource, so a script reads and writes fields on it as
//! if it were a plain reference; what it cannot do is keep the projection past
//! the borrow that justifies it.

use acacia_ecs::{Borrow, BorrowMut, Resource};

use super::ScriptCtx;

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
}
