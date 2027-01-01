//! Dimension-neutral physics primitives shared across 2D and 3D physics.

#![forbid(unsafe_code)]

pub mod backend;
pub mod character;
pub mod collider;
pub mod config;
pub mod engine;
pub mod events;
pub mod force_buffer;
pub mod inspection;
pub mod joint;
pub mod joint_serde;
pub mod material;
pub mod math;
pub mod node_descriptors;
pub mod parent_transform_cache;
pub mod script;
pub mod sync;
pub mod writeback;

pub use backend::PhysicsLiveEntities;
pub use character::{
    CharacterController, CharacterControllerError, CharacterHit, CharacterMotionBuffer, CharacterMotionBuffer2D,
    CharacterMotionBuffer3D, CharacterShape, CharacterWorldQuery, CollisionFlags, MAX_DEPENETRATION_PER_FRAME,
    clear_deactivated_controller_state, resolve_character_motion, update_character_controller_state,
};
pub use collider::{Collider, ColliderError};
pub use config::gravity_to_value_array;
pub use config::{
    PhysicsError, RigidbodyError, fixed_update_delta, load_config_from_table, prepare_config_apply,
    validate_base_config, validate_non_negative_f32, validate_positive_f32,
};
pub use events::ContactPoint;
pub use force_buffer::{ForceBuffer, ForceEntry};
pub use joint::{Joint, JointError, JointMotor, evaluate_joint_break};
pub use material::PhysicsMaterial;
pub use math::PhysicsVector;
pub use parent_transform_cache::PhysicsParentTransformCache;
pub use sync::{MAX_PARENT_CHAIN_DEPTH, resolve_owning_body_by};
pub use writeback::f32_slice_bits_equal;

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
