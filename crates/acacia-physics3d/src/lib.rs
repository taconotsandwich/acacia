#![forbid(unsafe_code)]

pub mod backend;
pub mod components;
pub mod events;
pub mod node_descriptors;
pub mod queries;
pub mod resources;
pub mod systems;

pub use backend::PhysicsBackend3D;
pub use components::{
    CharacterController3D, CharacterShape3D, Collider3D, ColliderProps3D, Joint3D, JointAxesMask3D, JointType3D,
    Rigidbody3D,
};
pub use events::{CollisionEvent3D, ContactPoint3D, JointBrokenEvent3D, TriggerEvent3D};
pub use node_descriptors::{
    register_character_controller_descriptor, register_collider_descriptor, register_collider_props_descriptor,
    register_rigidbody_descriptor,
};
pub use queries::{OverlapHit3D, PhysicsHit3D, QueryShape3D};
pub use resources::{
    DebugDrawBuffer3D, DebugDrawCommand3D, ForceBuffer3D, ForceEntry3D, PhysicsConfig3D, PhysicsDebugConfig3D,
    PhysicsDebugFlags3D, PhysicsWorld3D, register_physics_3d_inspection,
};
pub use systems::{
    CharacterMotionBuffer3D, character_clear_deactivated_3d, character_move_3d, joint_break_check_3d, joint_sync_3d,
    physics_cleanup_3d, physics_debug_draw, physics_publish_events_3d, physics_step_3d, physics_sync_3d,
    physics_writeback_3d,
};
