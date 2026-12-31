#![forbid(unsafe_code)]

pub mod backend;
pub mod components;
pub mod engine;
pub mod events;
pub mod node_descriptors;
pub mod queries;
pub mod resources;
pub mod systems;

pub use acacia_physics_core::{JointMotor, PhysicsLayerMask, PhysicsLiveEntities};
pub use backend::PhysicsBackend3D;
pub use components::{
    CharacterController3D, CharacterShape3D, Collider3D, ColliderShape3D, Joint3D, JointKind3D, Rigidbody3D,
};
pub use events::{CollisionEvent3D, ContactPoint3D, JointBrokenEvent3D, TriggerEvent3D};
pub use node_descriptors::{
    register_character_controller_descriptor_3d, register_collider_descriptor_3d, register_joint_descriptor_3d,
    register_rigidbody_descriptor_3d,
};
pub use queries::{PhysicsHit3D, PhysicsOverlap3D, PhysicsQueryFilter3D, QueryTriggerMode3D};
pub use resources::{
    DebugDrawBuffer, DebugDrawCommand, ForceBuffer3D, ForceEntry3D, PhysicsDebugConfig, PhysicsDebugFlags,
    PhysicsSettings3D, PhysicsWorld3D, register_physics_3d_inspection,
};
pub use systems::{
    character_clear_deactivated_3d, character_move_3d, joint_break_check_3d, joint_sync_3d, physics_cleanup_3d,
    physics_debug_draw, physics_publish_events_3d, physics_step_3d, physics_sync_3d, physics_writeback_3d,
};

pub mod script;
#[cfg(feature = "native-scripts")]
mod script_world;

#[cfg(test)]
#[path = "tests/test_support/mod.rs"]
mod test_support;
