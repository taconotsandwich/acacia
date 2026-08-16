//! ECS systems wiring the navigation runtime into the schedule. The modules
//! provide agent steering, RVO integration, obstacle carving, configuration,
//! and debug systems used by the plugin.

pub mod agent;
pub mod obstacle;
pub mod rvo;

pub use acacia_navigation3d::systems::debug;
pub use acacia_navigation_core::systems::{apply_config_area_costs_system, config, nav_debug_draw};
pub use agent::nav_mesh_agent_system;
pub use obstacle::nav_mesh_obstacle_system;
pub use rvo::rvo_system;
