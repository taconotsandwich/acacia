//! Direct resource access, through the host's resource-name seam.
//!
//! The world keys resources by `core::any::TypeId`, which is process-global only
//! within one compilation graph - so the component-identity landmine applies here
//! too, and these two generics go through the same kind of seam
//! ([`ResourceIds`](super::ResourceIds)): the resource's canonical name resolves
//! to a host-instantiated accessor, which is what actually touches the resource
//! map. There are deliberately **no** domain service methods here: input, audio,
//! time and every other engine service is a plain resource reached through these
//! two generics.

use acacia_ecs::Resource;

use super::ScriptCtx;

impl ScriptCtx {
    /// Shared access to resource `T`, or `None` if it is not present - or if the
    /// host has not exposed `T` to scripts at all.
    ///
    /// In a declared-access script, `T` must be declared (`resource_read` or the
    /// stronger `resource_write`); otherwise this panics crudely.
    pub fn resource<T: Resource>(&self) -> Option<&T> {
        self.resource_ref::<T>()
    }

    /// Exclusive access to resource `T`, or `None` if it is not present - or if
    /// the host has not exposed `T` to scripts at all.
    ///
    /// In a declared-access script, `T` must be declared `resource_write`;
    /// otherwise this panics crudely.
    pub fn resource_mut<T: Resource>(&mut self) -> Option<&mut T> {
        self.resource_mut_ref::<T>()
    }
}
