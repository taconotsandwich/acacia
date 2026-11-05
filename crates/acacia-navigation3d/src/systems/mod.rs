//! ECS systems and helpers for the 3D navigation runtime.

pub mod agent;
pub mod debug;
pub mod obstacle;
pub mod rvo;

pub use acacia_navigation_core::systems::{apply_config_area_costs_system, config, nav_debug_draw};
pub use agent::{AgentQuery3D, nav_mesh_agent_system, update_nav_mesh_agents_3d};
pub use debug::nav_debug_draw_3d;
pub use obstacle::{
    ObservedObstacle3D, ObstacleQuery3D, collect_nav_mesh_obstacles_3d, nav_mesh_obstacle_system,
    update_nav_mesh_obstacles,
};
pub use rvo::{RvoAgentQuery3D, integrate_rvo_agents_3d, rvo_system};
