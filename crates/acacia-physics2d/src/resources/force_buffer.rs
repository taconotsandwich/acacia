//! `ForceBuffer2D` — frame-coherent force/impulse/torque commands.

use core::ops::{Deref, DerefMut};

use acacia_core::Vector2;
use acacia_ecs::Resource;
use acacia_physics_core::ForceBuffer;

pub type ForceEntry2D = acacia_physics_core::ForceEntry<Vector2, f32>;

/// The forces, impulses and torques queued for the next 2D physics step. A
/// resource type of its own rather than an alias of the shared buffer, so a
/// script reaches it by the name `ForceBuffer2D`.
#[derive(Debug, Clone, Default)]
pub struct ForceBuffer2D(ForceBuffer<Vector2, f32>);

impl ForceBuffer2D {
    pub fn new() -> Self {
        Self::default()
    }
}

impl Deref for ForceBuffer2D {
    type Target = ForceBuffer<Vector2, f32>;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl DerefMut for ForceBuffer2D {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}

impl Resource for ForceBuffer2D {}
