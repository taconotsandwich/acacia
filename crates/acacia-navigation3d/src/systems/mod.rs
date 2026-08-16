//! ECS systems and helpers for the 3D navigation runtime.

pub mod agent;
pub mod debug;
pub mod obstacle;
pub mod rvo;

pub use acacia_navigation_core::systems::{apply_config_area_costs_system, config, nav_debug_draw};
pub use agent::{nav_mesh_agent_system, update_nav_mesh_agents_3d, AgentQuery3D};
pub use debug::nav_debug_draw_3d;
pub use obstacle::{
    collect_nav_mesh_obstacles_3d, nav_mesh_obstacle_system, update_nav_mesh_obstacles,
    ObservedObstacle3D, ObstacleQuery3D,
};
pub use rvo::{integrate_rvo_agents_3d, rvo_system, RvoAgentQuery3D};
