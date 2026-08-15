//! Registration helpers used by the transitional navigation facade.

use acacia_app::App;
use acacia_node::NodeComponentRegistry;

use crate::{
    register_nav_mesh_agent_2d_descriptor, register_nav_mesh_obstacle_2d_descriptor,
    register_nav_mesh_surface_2d_descriptor, NavMeshAgent2D, NavMeshObstacle2D, NavMeshSurface2D,
};

pub fn register_navigation2d_components(app: &mut App) {
    app.world
        .register_component::<NavMeshSurface2D>("NavMeshSurface2D");
    app.world
        .register_component::<NavMeshAgent2D>("NavMeshAgent2D");
    app.world
        .register_component::<NavMeshObstacle2D>("NavMeshObstacle2D");
}

pub fn register_navigation2d_node_descriptors(registry: &mut NodeComponentRegistry) {
    register_nav_mesh_surface_2d_descriptor(registry);
    register_nav_mesh_agent_2d_descriptor(registry);
    register_nav_mesh_obstacle_2d_descriptor(registry);
}
