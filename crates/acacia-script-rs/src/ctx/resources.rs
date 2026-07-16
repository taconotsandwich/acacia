//! Direct resource access - a thin forward to the world's typed resource map.
//!
//! Resources are keyed by `std::any::TypeId`, so this needs no name seam: it is
//! the same safe generic path the engine itself uses, and the component-identity
//! landmine does not apply. There are deliberately **no** domain service methods
//! here: input, audio, time and every other engine service is a plain resource
//! reached through these two generics.

use acacia_ecs::Resource;

use super::ScriptCtx;

impl ScriptCtx {
    /// Shared access to resource `T`, or `None` if it is not present.
    pub fn resource<T: Resource>(&self) -> Option<&T> {
        self.world_ref().get_resource::<T>()
    }

    /// Exclusive access to resource `T`, or `None` if it is not present.
    pub fn resource_mut<T: Resource>(&mut self) -> Option<&mut T> {
        self.world_mut().get_resource_mut::<T>()
    }
}
