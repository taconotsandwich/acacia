pub mod collider;
pub mod joint;
pub mod rigidbody;

pub type CharacterShape3D = acacia_physics_core::CharacterShape<glam::Vec3>;
pub type CharacterController3D = acacia_physics_core::CharacterController<glam::Vec3>;

pub use collider::{Collider3D, ColliderProps3D};
pub use joint::{Joint3D, JointAxesMask3D, JointType3D};
pub use rigidbody::Rigidbody3D;
