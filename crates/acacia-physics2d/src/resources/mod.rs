//! ECS resources for 2D physics.

pub mod force_buffer;
pub mod parent_transform_cache;
pub mod routing_cache;
pub mod settings;
pub mod world;

pub use force_buffer::{ForceBuffer2D, ForceEntry2D};
pub use parent_transform_cache::PhysicsParentTransformCache2D;
pub use routing_cache::PhysicsRoutingCache2D;
pub use settings::{PhysicsSettings2D, SimulationMode2D};
pub use world::{PhysicsBackendFactory2D, PhysicsWorld2D, PhysicsWorlds2D, register_physics_2d_inspection};
