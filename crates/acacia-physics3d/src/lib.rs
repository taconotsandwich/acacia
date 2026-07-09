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
    BodyType, CharacterController3D, CharacterShape3D, Collider3D, ColliderProps3D,
    CollisionFlags3D, CombineMode3D, Joint3D, JointAxesMask3D, JointMotor3D, JointType3D,
    PhysicsMaterial3D, Rigidbody3D,
};
pub use events::{
    CollisionEvent3D, CollisionEventKind3D, ContactPoint3D, JointBrokenEvent3D, TriggerEvent3D,
    TriggerEventKind3D,
};
pub use layers::{CollisionMatrix3D, Layers3D};
pub use node_descriptors::{
    register_character_controller_descriptor, register_collider_descriptor,
    register_collider_props_descriptor, register_rigidbody_descriptor,
};
pub use plugin::Physics3DPlugin;
pub use queries::{OverlapHit3D, PhysicsHit3D, QueryShape3D};
pub use resources::{
    DebugDrawBuffer3D, DebugDrawCommand3D, ForceBuffer3D, ForceEntry3D, Physics3DConfig,
    PhysicsDebugConfig3D, PhysicsDebugFlags3D, PhysicsWorld3D,
};
pub use systems::{
    character_move, joint_break_check, joint_sync, physics_cleanup, physics_debug_draw,
    physics_step, physics_sync, physics_writeback, CharacterMotionBuffer3D,
};
