//! Backend-agnostic 2D physics API for Acacia: components, events, scene
//! queries, the multi-world registry (`PhysicsWorlds2D`), and ECS systems
//! backed by [`PhysicsBackend2D`].

#![forbid(unsafe_code)]

pub mod app_ext;
pub mod backend;
pub mod components;
pub mod engine;
pub mod events;
pub mod node_descriptors;
pub mod queries;
pub mod resources;
pub mod systems;

pub use acacia_physics_core::PhysicsLayerMask;
pub use app_ext::AppPhysicsExt2D;
pub use backend::PhysicsBackend2D;
pub use components::{
    CharacterController2D, CharacterShape2D, Collider2D, ColliderShape2D, Interpolation, Joint2D, JointKind2D,
    PrevWorldTransform2D, Rigidbody2D, WorldId2D,
};
pub use events::{CollisionEvent2D, ContactPoint2D, JointBrokenEvent2D, TriggerEvent2D};
pub use node_descriptors::{
    register_character_controller_descriptor_2d, register_collider_descriptor_2d, register_joint_descriptor_2d,
    register_rigidbody_descriptor_2d,
};
pub use queries::{PhysicsHit2D, PhysicsOverlap2D, PhysicsQueryFilter2D, QueryTriggerMode2D};
pub use resources::{
    ForceBuffer2D, ForceEntry2D, PhysicsBackendFactory2D, PhysicsSettings2D, PhysicsWorld2D, PhysicsWorlds2D,
    SimulationMode2D, register_physics_2d_inspection,
};
pub use systems::{
    PhysicsSyncScratch2D, character_clear_deactivated_2d, character_move_2d, joint_break_check_2d, joint_sync_2d,
    physics_cleanup_2d, physics_publish_events_2d, physics_step_2d, physics_sync_2d, physics_writeback_2d,
};

pub mod script;
#[cfg(feature = "native-scripts")]
mod script_world;

#[cfg(test)]
#[path = "tests/test_support/mod.rs"]
mod test_support;
