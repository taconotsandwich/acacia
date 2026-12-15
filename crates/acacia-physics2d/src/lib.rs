//! 2D physics for Acacia, wrapping `rapier2d` behind a component-based ECS
//! interface.
//!
//! Slice A scope: `Rigidbody2D` + Circle/Box `Collider2D` + gravity + force
//! buffer + multi-world registry + script-driven `Simulate(dt)` mode +
//! `Interpolation` field.
//!
//! Slice B1 adds the interaction surface: `CollisionEvent2D` and
//! `TriggerEvent2D` (Enter / Stay / Exit + contact points), queries
//! (raycast / shapecast / overlap / point-inside) via `PhysicsQueryFilter2D`, and
//! collision filtering via `ColliderProps2D::filter`.

#![forbid(unsafe_code)]

pub mod app_ext;
pub mod backend;
pub mod components;
pub mod events;
pub mod node_descriptors;
pub mod queries;
pub mod resources;
pub mod systems;

pub use acacia_physics_core::PhysicsLayerMask;
pub use app_ext::{AppPhysicsExt2D, AppQueriesExt2D};
pub use backend::PhysicsBackend2D;
pub use components::{
    CharacterController2D, CharacterShape2D, Collider2D, ColliderProps2D, Interpolation, Joint2D, JointType2D,
    PrevWorldTransform2D, Rigidbody2D, WorldId2D,
};
pub use events::{CollisionEvent2D, ContactPoint2D, JointBrokenEvent2D, TriggerEvent2D};
pub use node_descriptors::{
    register_character_controller_descriptor_2d, register_collider_descriptor_2d,
    register_collider_props_descriptor_2d, register_rigidbody_descriptor_2d,
};
pub use queries::{PhysicsHit2D, PhysicsOverlap2D, PhysicsQueryFilter2D, QueryShape2D, QueryTriggerMode2D};
pub use resources::{
    ForceBuffer2D, ForceEntry2D, PhysicsBackendFactory2D, PhysicsConfig2D, PhysicsWorld2D, PhysicsWorlds2D,
    SimulationMode2D,
};
pub use systems::{
    CharacterMotionBuffer2D, PhysicsSyncScratch2D, character_clear_deactivated_2d, character_move_2d,
    joint_break_check_2d, joint_sync_2d, physics_cleanup_2d, physics_publish_events_2d, physics_step_2d,
    physics_sync_2d, physics_writeback_2d,
};
