//! ECS resources for 2D physics.

pub mod config;
pub mod force_buffer;
pub mod parent_transform_cache;
pub mod routing_cache;
pub mod world;

pub use config::{Physics2DConfig, SimulationMode};
pub use force_buffer::{ForceBuffer2D, ForceEntry2D};
pub use parent_transform_cache::PhysicsParentTransformCache2D;
pub use routing_cache::Physics2DRoutingCache;
pub use world::{PhysicsBackend2DFactory, PhysicsWorld2D, PhysicsWorlds2D};
