//! Combined 2D/3D navigation plugin retained by the navigation hub.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_navigation2d::{NavMeshAgent2D, NavMeshObstacle2D, NavMeshSurface2D};
use acacia_navigation3d::{
    systems::nav_debug_draw_3d, NavMeshAgent3D, NavMeshAreaModifier, NavMeshObstacle3D,
    NavMeshSurface3D, OffMeshLink,
};
use acacia_navigation_core::{
    install_navigation_runtime, NAV_AGENT_UPDATE_SET, NAV_DEBUG_DRAW_SET, NAV_OBSTACLE_CARVE_SET,
    NAV_RVO_STEP_SET,
};
use acacia_node::NodeComponentRegistry;

use crate::node_descriptors::{
    register_nav_mesh_agent_2d_descriptor, register_nav_mesh_agent_3d_descriptor,
    register_nav_mesh_area_modifier_descriptor, register_nav_mesh_obstacle_2d_descriptor,
    register_nav_mesh_obstacle_3d_descriptor, register_nav_mesh_surface_2d_descriptor,
    register_nav_mesh_surface_3d_descriptor, register_off_mesh_link_descriptor,
};
use crate::systems::{nav_mesh_agent_system, nav_mesh_obstacle_system, rvo_system};

pub use acacia_navigation3d::NavigationPluginError;

struct NavigationSystemsRegistered;

/// Engine plugin that installs the combined 2D/3D navigation runtime.
pub struct NavigationPlugin;

impl NavigationPlugin {
    /// Register both dimensions' navigation descriptors.
    pub fn try_register_node_components(app: &mut App) -> Result<(), NavigationPluginError> {
        if app.world.get_resource::<NodeComponentRegistry>().is_none() {
            app.world.insert_resource(NodeComponentRegistry::new());
        }
        let registry = app
            .world
            .get_resource_mut::<NodeComponentRegistry>()
            .ok_or(NavigationPluginError::MissingNodeComponentRegistry)?;
        register_nav_mesh_surface_3d_descriptor(registry);
        register_nav_mesh_surface_2d_descriptor(registry);
        register_nav_mesh_agent_3d_descriptor(registry);
        register_nav_mesh_agent_2d_descriptor(registry);
        register_nav_mesh_obstacle_3d_descriptor(registry);
        register_nav_mesh_obstacle_2d_descriptor(registry);
        register_nav_mesh_area_modifier_descriptor(registry);
        register_off_mesh_link_descriptor(registry);
        Ok(())
    }
}

impl Plugin for NavigationPlugin {
    fn build(&self, app: &mut App) {
        if !app.schedule.insert_marker::<NavigationSystemsRegistered>() {
            return;
        }

        app.world
            .register_component::<NavMeshSurface3D>("NavMeshSurface3D");
        app.world
            .register_component::<NavMeshSurface2D>("NavMeshSurface2D");
        app.world
            .register_component::<NavMeshAgent3D>("NavMeshAgent3D");
        app.world
            .register_component::<NavMeshAgent2D>("NavMeshAgent2D");
        app.world
            .register_component::<NavMeshObstacle3D>("NavMeshObstacle3D");
        app.world
            .register_component::<NavMeshObstacle2D>("NavMeshObstacle2D");
        app.world
            .register_component::<NavMeshAreaModifier>("NavMeshAreaModifier");
        app.world.register_component::<OffMeshLink>("OffMeshLink");

        if let Err(error) = Self::try_register_node_components(app) {
            tracing::warn!("{error}");
        }
        install_navigation_runtime(app);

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
        app.schedule
            .add_system_to_set(Phase::PreRender, NAV_DEBUG_DRAW_SET, nav_debug_draw_3d);
    }
}
