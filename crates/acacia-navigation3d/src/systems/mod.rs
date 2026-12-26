//! ECS systems and helpers for the 3D navigation runtime.

pub mod agent;
mod auto_bake;
pub mod config;
pub mod debug;
pub mod nav_mesh_debug;
pub mod obstacle;
pub mod rvo;
pub mod step;
mod surface_warning;

pub use agent::{AgentQuery3D, nav_mesh_agent_system_3d, update_nav_mesh_agents_3d};
pub(crate) use auto_bake::auto_bake_is_pending;
pub use auto_bake::auto_bake_system_3d;
pub use config::sync_area_costs_system_3d;
pub use debug::nav_debug_draw_3d;
pub use nav_mesh_debug::nav_debug_draw_nav_mesh_3d;
pub use obstacle::{ObservedObstacle3D, ObstacleQuery3D, collect_nav_mesh_obstacles_3d, nav_mesh_obstacle_system_3d};
pub use rvo::{RvoAgentQuery3D, integrate_rvo_agents_3d, rvo_system_3d};
pub use step::rvo_step_system_3d;
pub(crate) use surface_warning::{
    CHECK_EMPTY_NAV_SURFACES_3D_SET, set_pending_nav_surfaces_3d, warn_empty_nav_mesh_surfaces_3d_system,
};
