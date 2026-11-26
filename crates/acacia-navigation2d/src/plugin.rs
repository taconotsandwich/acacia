//! Registration and scheduling for the 2D navigation runtime.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_navigation::{
    runtime::{
        NAV_AGENT_UPDATE_SET, NAV_OBSTACLE_CARVE_SET, NAV_RVO_STEP_SET, NavigationPluginError,
    },
    rvo::RvoAgentRegistry,
};
use acacia_navigation_core::install_navigation_runtime;
use acacia_node::NodeComponentRegistry;

use crate::{
    NavMeshAgent2D, NavMeshObstacle2D, NavMeshSurface2D, register_nav_mesh_agent_2d_descriptor,
    register_nav_mesh_obstacle_2d_descriptor, register_nav_mesh_surface_2d_descriptor,
};
use crate::{nav_mesh_agent_system, nav_mesh_obstacle_system, rvo_system};

struct Navigation2DSystemsRegistered;

/// Engine plugin that installs the 2D navigation runtime.
pub struct NavigationPlugin2D;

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

impl NavigationPlugin2D {
    pub fn try_register_node_components(app: &mut App) -> Result<(), NavigationPluginError> {
        if app.world.get_resource::<NodeComponentRegistry>().is_none() {
            app.world.insert_resource(NodeComponentRegistry::new());
        }
        let registry = app
            .world
            .get_resource_mut::<NodeComponentRegistry>()
            .ok_or(NavigationPluginError::MissingNodeComponentRegistry)?;
        register_navigation2d_node_descriptors(registry);
        Ok(())
    }
}

impl Plugin for NavigationPlugin2D {
    fn build(&self, app: &mut App) {
        if !app
            .schedule
            .insert_marker::<Navigation2DSystemsRegistered>()
        {
            return;
        }

        register_navigation2d_components(app);
        if let Err(error) = Self::try_register_node_components(app) {
            tracing::warn!("{error}");
        }
        install_navigation_runtime(app);
        app.add_resource(RvoAgentRegistry::<NavMeshAgent2D>::default());

        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            NAV_OBSTACLE_CARVE_SET,
            nav_mesh_obstacle_system,
        );
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            NAV_AGENT_UPDATE_SET,
            nav_mesh_agent_system,
        );
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, NAV_RVO_STEP_SET, rvo_system);
    }
}
