//! 3D navmesh baking, runtime queries, agents, avoidance, and tiled streaming.

#![forbid(unsafe_code)]

pub mod bake;
pub mod components;
pub mod node_descriptors;
pub mod plugin;
pub mod resources;
pub mod systems;

pub use components::{NavMeshAgent3D, NavMeshAreaModifier, NavMeshObstacle3D, NavMeshSurface3D};
pub use node_descriptors::{
    register_nav_mesh_agent_3d_descriptor, register_nav_mesh_area_modifier_descriptor,
    register_nav_mesh_obstacle_3d_descriptor, register_nav_mesh_surface_3d_descriptor,
    register_off_mesh_link_descriptor,
};
pub use plugin::{
    NavigationPlugin3D, register_navigation3d_components, register_navigation3d_node_descriptors,
};
pub use resources::bake_all_from_world;
pub use systems::{nav_mesh_agent_system, nav_mesh_obstacle_system, rvo_system};
