//! 2D physics for Acacia, wrapping `rapier2d`.
//!
//! This is a foundation scaffold. The runtime (Rigidbody2D, Collider2D,
//! Joint2D, CharacterController2D, queries, events) lands in the `2d/physics`
//! branch — see the design notes.

use acacia_app::{App, Plugin};

/// Plugin scaffold for 2D physics. The `2d/physics` branch fills in component
/// registration, the rapier2d world resource, FixedUpdate systems, queries,
/// and collision events.
pub struct Physics2DPlugin;

impl Plugin for Physics2DPlugin {
    fn build(&self, _app: &mut App) {
        // Intentionally empty in the foundation branch.
    }
}
