//! 2D physics for Acacia, wrapping `rapier2d` behind a component-based ECS
//! interface. See the design notes
//! for the full design.
//!
//! Slice A scope: `Rigidbody2D` + Circle/Box `Collider2D` + gravity + force
//! buffer + multi-world registry + script-driven `Simulate(dt)` mode +
//! `Interpolation2D` field.
//!
//! Slice B1 adds the interaction surface: `CollisionEvent2D` and
//! `TriggerEvent2D` (Enter / Stay / Exit + contact points), queries
//! (raycast / shapecast / overlap / point-inside) via `PhysicsQuery2D`, and
//! collision filtering via `ColliderProps2D::filter`.

pub mod app_ext;
pub mod backend;
pub mod components;
pub mod events;
#[cfg(feature = "ffi")]
pub mod ffi;
pub mod node_descriptors;
pub mod queries;
pub mod resources;
pub mod systems;

pub use app_ext::{AppPhysicsExt2D, AppQueriesExt2D};
pub use backend::{PhysicsBackend2D, PhysicsLiveEntities2D};
pub use components::{
    BodyType2D, CharacterController2D, CharacterShape2D, Collider2D, ColliderProps2D,
    CollisionFlags2D, CombineMode2D, ForceMode2D, Interpolation2D, Joint2D, JointMotor2D,
    JointType2D, PhysicsMaterial2D, PrevGlobalTransform2D, Rigidbody2D, WorldId2D,
};
pub use events::{
    CollisionEvent2D, CollisionEventKind2D, ContactPoint2D, JointBreakEvent2D, TriggerEvent2D,
    TriggerEventKind2D,
};
pub use node_descriptors::{
    register_character_controller_descriptor_2d, register_collider_descriptor_2d,
    register_collider_props_descriptor_2d, register_rigidbody_descriptor_2d,
};
pub use queries::{OverlapHit2D, PhysicsHit2D, PhysicsQuery2D, QueryShape2D, QueryTriggerMode2D};
pub use resources::{
    ForceBuffer2D, ForceEntry2D, PhysicsBackendFactory2D, PhysicsConfig2D, PhysicsWorld2D,
    PhysicsWorlds2D, SimulationMode2D,
};
pub use systems::{
    CharacterMotionBuffer2D, PhysicsSyncScratch2D, character_clear_deactivated_2d,
    character_move_2d, joint_break_check_2d, joint_sync_2d, physics_cleanup_2d,
    physics_publish_events_2d, physics_step_2d, physics_sync_2d, physics_writeback_2d,
};
