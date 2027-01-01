//! Component types for 2D physics.

pub mod collider;
pub mod joint;
pub mod rigidbody;

pub type CharacterShape2D = acacia_physics_core::CharacterShape<acacia_core::Vector2>;
pub type CharacterController2D = acacia_physics_core::CharacterController<acacia_core::Vector2>;

pub use collider::{Collider2D, ColliderShape2D};
pub use joint::{Joint2D, JointKind2D};
pub use rigidbody::{Interpolation, PrevWorldTransform2D, Rigidbody2D, WorldId2D};
