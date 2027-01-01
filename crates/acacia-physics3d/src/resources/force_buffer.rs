//! `ForceBuffer3D` — frame-coherent force/impulse/torque commands.

use core::ops::{Deref, DerefMut};

use acacia_core::Vector3;
use acacia_ecs::Resource;
use acacia_physics_core::ForceBuffer;

pub type ForceEntry3D = acacia_physics_core::ForceEntry<Vector3, Vector3>;

/// The forces, impulses and torques queued for the next 3D physics step. A
/// resource type of its own rather than an alias of the shared buffer, so a
/// script reaches it by the name `ForceBuffer3D`.
#[derive(Debug, Clone, Default)]
pub struct ForceBuffer3D(ForceBuffer<Vector3, Vector3>);

impl ForceBuffer3D {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Deref for ForceBuffer3D {
    type Target = ForceBuffer<Vector3, Vector3>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for ForceBuffer3D {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl Resource for ForceBuffer3D {}
