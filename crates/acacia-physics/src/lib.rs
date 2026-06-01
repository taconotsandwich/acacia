pub mod components;
pub(crate) mod conversions;
pub mod events;
pub mod layers;
pub mod node_descriptors;
pub mod plugin;
pub mod queries;
pub mod resources;
pub mod systems;

pub use components::{
    BodyType, CharacterController3D, CharacterShape, Collider, ColliderProps, CollisionFlags,
    CombineMode, Joint, JointAxesMask, JointMotor, JointType, PhysicsMaterial, Rigidbody3D,
};
pub use events::{
    CollisionEvent, CollisionEventKind, ContactPoint, JointBrokenEvent, TriggerEvent,
    TriggerEventKind,
};
pub use layers::{CollisionMatrix, Layers};
pub use node_descriptors::{
    register_character_controller_descriptor, register_collider_descriptor,
    register_collider_props_descriptor, register_rigidbody_descriptor,
};
pub use plugin::PhysicsPlugin;
pub use queries::{OverlapHit, PhysicsHit, QueryShape};
pub use resources::{
    DebugDrawBuffer, DebugDrawCommand, ForceBuffer, ForceEntry, PhysicsConfig, PhysicsDebugConfig,
    PhysicsDebugFlags, PhysicsWorld,
};
pub use systems::{
    character_move, joint_break_check, joint_sync, physics_cleanup, physics_debug_draw,
    physics_step, physics_sync, physics_writeback, CharacterMotionBuffer,
};
