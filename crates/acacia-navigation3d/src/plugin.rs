//! Registration and scheduling for the 3D navigation runtime.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_navigation::{
    runtime::{
        NAV_AGENT_UPDATE_SET, NAV_DEBUG_DRAW_SET, NAV_OBSTACLE_CARVE_SET, NAV_RVO_STEP_SET,
        NavigationPluginError,
    },
    rvo::RvoAgentRegistry,
};
use acacia_navigation_core::install_navigation_runtime;
use acacia_navigation_core::off_mesh_link::OffMeshLink;
use acacia_node::NodeComponentRegistry;

use crate::components::{NavMeshAgent3D, NavMeshAreaModifier, NavMeshObstacle3D, NavMeshSurface3D};
use crate::node_descriptors::{
    register_nav_mesh_agent_3d_descriptor, register_nav_mesh_area_modifier_descriptor,
    register_nav_mesh_obstacle_3d_descriptor, register_nav_mesh_surface_3d_descriptor,
    register_off_mesh_link_descriptor,
};
use crate::systems::{
    nav_debug_draw_3d, nav_mesh_agent_system, nav_mesh_obstacle_system, rvo_system,
};

struct Navigation3DSystemsRegistered;

/// Engine plugin that installs the 3D navigation runtime.
pub struct NavigationPlugin3D;

/// Register every 3D navigation component with the ECS world.
pub fn register_navigation3d_components(app: &mut App) {
    app.world
        .register_component::<NavMeshSurface3D>("NavMeshSurface3D");
    app.world
        .register_component::<NavMeshAgent3D>("NavMeshAgent3D");
    app.world
        .register_component::<NavMeshObstacle3D>("NavMeshObstacle3D");
    app.world
        .register_component::<NavMeshAreaModifier>("NavMeshAreaModifier");
    app.world.register_component::<OffMeshLink>("OffMeshLink");
}

/// Register every 3D navigation node descriptor.
pub fn register_navigation3d_node_descriptors(registry: &mut NodeComponentRegistry) {
    register_nav_mesh_surface_3d_descriptor(registry);
    register_nav_mesh_agent_3d_descriptor(registry);
    register_nav_mesh_obstacle_3d_descriptor(registry);
    register_nav_mesh_area_modifier_descriptor(registry);
    register_off_mesh_link_descriptor(registry);
}

impl NavigationPlugin3D {
    pub fn try_register_node_components(app: &mut App) -> Result<(), NavigationPluginError> {
        if app.world.get_resource::<NodeComponentRegistry>().is_none() {
            app.world.insert_resource(NodeComponentRegistry::new());
        }
        let registry = app
            .world
            .get_resource_mut::<NodeComponentRegistry>()
            .ok_or(NavigationPluginError::MissingNodeComponentRegistry)?;
        register_navigation3d_node_descriptors(registry);
        Ok(())
    }
}

impl Plugin for NavigationPlugin3D {
    fn build(&self, app: &mut App) {
        if !app
            .schedule
            .insert_marker::<Navigation3DSystemsRegistered>()
        {
            return;
        }

        register_navigation3d_components(app);
        if let Err(error) = Self::try_register_node_components(app) {
            tracing::warn!("{error}");
        }
        install_navigation_runtime(app);
        app.add_resource(RvoAgentRegistry::<NavMeshAgent3D>::default());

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
