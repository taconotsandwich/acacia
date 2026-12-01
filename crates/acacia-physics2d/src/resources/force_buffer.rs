//! `ForceBuffer2D` — frame-coherent force/impulse/torque commands.

use glam::Vec2;

pub type ForceEntry2D = acacia_physics_core::ForceEntry<Vec2, f32>;
pub type ForceBuffer2D = acacia_physics_core::ForceBuffer<Vec2, f32>;
