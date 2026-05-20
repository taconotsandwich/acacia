//! Component types for 2D physics.

pub mod collider;
pub mod material;
pub mod rigidbody;

pub use collider::{Collider2D, ColliderProps2D};
pub use material::{CombineMode2D, PhysicsMaterial2D};
pub use rigidbody::{
    BodyType, ForceMode2D, Interpolation2D, PrevGlobalTransform2D, Rigidbody2D, World2DId,
};
