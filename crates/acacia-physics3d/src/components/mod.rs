pub mod collider;
pub mod joint;
pub mod rigidbody;

pub type CharacterShape3D = acacia_physics_core::CharacterShape<acacia_core::Vector3>;
pub type CharacterController3D = acacia_physics_core::CharacterController<acacia_core::Vector3>;

pub use collider::{Collider3D, ColliderShape3D};
pub use joint::{Joint3D, JointKind3D};
pub use rigidbody::Rigidbody3D;
