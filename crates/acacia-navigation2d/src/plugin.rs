//! Registration and scheduling for the 2D navigation runtime.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_navigation::runtime::{
    NAV_AGENT_UPDATE_SET, NAV_CONFIG_INIT_SET, NAV_DEBUG_DRAW_SET, NAV_OBSTACLE_CARVE_SET,
    NAV_RVO_STEP_SET, NavigationPluginError, install_navigation_runtime,
};
use acacia_node::NodeComponentRegistry;

use crate::systems::{
    auto_bake_system, nav_debug_draw_2d, nav_debug_draw_navmesh_2d, nav_mesh_agent_system_2d,
    nav_mesh_obstacle_system_2d, rvo_step_system_2d, rvo_system_2d, sync_area_costs_system_2d,
};
use crate::world::{Avoidance2D, NavigationWorld2D};
use crate::{
    NavMeshAgent2D, NavMeshObstacle2D, NavMeshSurface2D, register_nav_mesh_agent_2d_descriptor,
    register_nav_mesh_obstacle_2d_descriptor, register_nav_mesh_surface_2d_descriptor,
};
use crate::{NavMeshSource, NavigationConfig2D};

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
    app.world
        .register_component::<NavMeshSource>("NavMeshSource");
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
        app.register_settings::<NavigationConfig2D>();
        app.add_resource(NavigationWorld2D::new());
        app.add_resource(Avoidance2D::default());
        app.schedule.add_exclusive_system_to_set(
            Phase::FixedUpdate,
            "NavAutoBake",
            auto_bake_system,
        );
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "NavAutoBake", NAV_OBSTACLE_CARVE_SET);

        // Added after the shared config system, so the world copies the costs
        // the settings wrote in the same tick.
        app.schedule.add_system_to_set(
            Phase::EarlyUpdate,
            NAV_CONFIG_INIT_SET,
            sync_area_costs_system_2d,
        );
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            NAV_OBSTACLE_CARVE_SET,
            nav_mesh_obstacle_system_2d,
        );
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            NAV_AGENT_UPDATE_SET,
            nav_mesh_agent_system_2d,
        );
        // Systems in one set run in insertion order: step, then integrate.
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, NAV_RVO_STEP_SET, rvo_step_system_2d);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, NAV_RVO_STEP_SET, rvo_system_2d);
        // The shared installer put the clear system first in this set.
        app.schedule.add_system_to_set(
            Phase::PreRender,
            NAV_DEBUG_DRAW_SET,
            nav_debug_draw_navmesh_2d,
        );
        app.schedule
            .add_system_to_set(Phase::PreRender, NAV_DEBUG_DRAW_SET, nav_debug_draw_2d);
    }
}
