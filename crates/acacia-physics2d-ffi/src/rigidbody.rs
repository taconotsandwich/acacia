//! The `Rigidbody2D` entry points: whole-component get/set, linear and angular
//! velocity, force / impulse / torque application, and wake-up.
//!
//! During script dispatch the engine defers world mutations to a command buffer
//! flushed at the phase boundary, so the world stays immutable mid-phase; a
//! per-script read-through overlay gives read-your-writes. The 3D
//! `acacia_rigidbody3d_*` surface follows the same rules.

mod access;

mod component;
pub use component::{acacia_rigidbody2d_get, acacia_rigidbody2d_set};

mod forces;
pub use forces::{
    acacia_rigidbody2d_add_force, acacia_rigidbody2d_add_force_at_point, acacia_rigidbody2d_add_impulse,
    acacia_rigidbody2d_add_impulse_at_point, acacia_rigidbody2d_add_torque, acacia_rigidbody2d_add_torque_impulse,
};

mod velocity;
pub use velocity::{
    acacia_rigidbody2d_get_angular_velocity, acacia_rigidbody2d_get_linear_velocity,
    acacia_rigidbody2d_set_angular_velocity, acacia_rigidbody2d_set_linear_velocity,
};

mod wake;
pub use wake::acacia_rigidbody2d_wake_up;
