//! ECS systems wiring the navigation runtime into the schedule. Foundation
//! provides stub systems with the signatures expected by the plugin. The
//! `ecs-systems` fan-out branch fills in agent steering, RVO integration,
//! and obstacle carving.

pub mod agent;
pub mod config;
pub mod debug;
pub mod obstacle;
pub mod rvo;

pub use agent::nav_mesh_agent_system;
pub use config::apply_config_area_costs_system;
pub use debug::nav_debug_draw;
pub use obstacle::nav_mesh_obstacle_system;
pub use rvo::rvo_system;
