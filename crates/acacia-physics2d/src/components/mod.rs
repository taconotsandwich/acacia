//! Component types for 2D physics.

pub mod collider;
pub mod joint;
pub mod rigidbody;

pub type CharacterShape2D = acacia_physics_core::CharacterShape<glam::Vec2>;
pub type CharacterController2D = acacia_physics_core::CharacterController<glam::Vec2>;

pub use collider::{Collider2D, ColliderProps2D};
pub use joint::{Joint2D, JointType2D};
pub use rigidbody::{Interpolation2D, PrevGlobalTransform2D, Rigidbody2D, WorldId2D};
