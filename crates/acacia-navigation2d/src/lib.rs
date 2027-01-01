//! 2D navigation: XY navmeshes and queries over them, components,
//! descriptors, and runtime system helpers.

#![forbid(unsafe_code)]

pub mod bake;
mod bake_mesh;
mod collect;
pub mod components;
pub mod engine;
pub mod nav_mesh;
pub mod node_descriptors;
#[cfg(feature = "physics-2d")]
pub mod physics;
pub mod plugin;
pub mod query;
pub mod settings;
pub mod source;
pub mod systems;
mod warp;
pub mod world;

pub use bake::{BakeError2D, NavMeshBakeSettings2D, NavMeshBuilder2D};
pub use components::{NavMeshAgent2D, NavMeshObstacle2D, NavMeshSurface2D, ObstacleShape2D};
pub use nav_mesh::{NavMesh2D, NavMeshPolygon2D, NavMeshStats2D};
pub use node_descriptors::{
    register_nav_mesh_agent_2d_descriptor, register_nav_mesh_obstacle_2d_descriptor,
    register_nav_mesh_surface_2d_descriptor,
};
pub use settings::NavigationSettings2D;
pub type NavPath2D = acacia_navigation::path::NavPath<acacia_core::Vector2>;
pub use plugin::{NavigationPlugin2D, register_navigation_2d_components, register_navigation_2d_node_descriptors};
pub use query::{NavMeshHit2D, NavMeshQuery2D, NavRaycastHit2D};
pub use source::{NavMeshSource2D, SourceOutline};
pub use systems::{
    AgentQuery2D, ObservedObstacle2D, ObstacleQuery2D, RvoAgentQuery2D, auto_bake_system,
    collect_nav_mesh_obstacles_2d, integrate_rvo_agents_2d, nav_debug_draw_2d, nav_debug_draw_nav_mesh_2d,
    nav_mesh_agent_system_2d, nav_mesh_obstacle_system_2d, rvo_step_system_2d, rvo_system_2d,
    sync_area_costs_system_2d, update_nav_mesh_agents_2d, update_nav_mesh_obstacles_2d,
};
pub use world::{Avoidance2D, NavigationWorld2D, PathHandle2D};

pub mod script;
