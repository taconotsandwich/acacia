//! 2D navigation: XY navmeshes and queries over them, components,
//! descriptors, and runtime system helpers.

#![forbid(unsafe_code)]

pub mod bake;
pub mod components;
pub mod navmesh;
pub mod node_descriptors;
pub mod path;
pub mod plugin;
pub mod query;
pub mod systems;
pub mod world;

pub use bake::BakeError2D;
pub use components::{NavMeshAgent2D, NavMeshObstacle2D, NavMeshSurface2D, ObstacleShape2D};
pub use navmesh::{NavMesh2D, NavMeshPolygon2D};
pub use node_descriptors::{
    register_nav_mesh_agent_2d_descriptor, register_nav_mesh_obstacle_2d_descriptor,
    register_nav_mesh_surface_2d_descriptor,
};
pub use path::NavPath2D;
pub use plugin::{
    NavigationPlugin2D, register_navigation2d_components, register_navigation2d_node_descriptors,
};
pub use query::{NavMeshHit2D, NavMeshQuery2D, NavMeshRaycastResult2D};
pub use systems::{
    AgentQuery2D, NavigationQuery2D, ObservedObstacle2D, ObstacleQuery2D, RvoAgentQuery2D,
    collect_nav_mesh_obstacles_2d, integrate_rvo_agents_2d, nav_mesh_agent_system,
    nav_mesh_obstacle_system, rvo_system, update_nav_mesh_agents_2d,
};
pub use world::{NavigationWorld2D, PathHandle2D};
