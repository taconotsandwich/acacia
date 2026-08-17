//! Component types for 2D physics.

pub mod character;
pub mod collider;
pub mod joint;
pub mod material;
pub mod rigidbody;

pub use character::{CharacterController2D, CharacterShape2D, CollisionFlags2D};
pub use collider::{Collider2D, ColliderProps2D};
pub use joint::{Joint2D, JointMotor2D, JointType2D};
pub use material::{CombineMode2D, PhysicsMaterial2D};
pub use rigidbody::{
    BodyType2D, ForceMode2D, Interpolation2D, PrevGlobalTransform2D, Rigidbody2D, WorldId2D,
};
