//! Registration and scheduling for the 3D navigation runtime.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_node::NodeComponentRegistry;

use crate::components::{NavMeshAgent3D, NavMeshAreaModifier, NavMeshObstacle3D, NavMeshSurface3D};
use crate::config::NavigationConfig;
use crate::debug::{NavDebugConfig, NavDebugDrawBuffer};
use crate::events::OffMeshLinkTraversal;
use crate::node_descriptors::{
    register_nav_mesh_agent_3d_descriptor, register_nav_mesh_area_modifier_descriptor,
    register_nav_mesh_obstacle_3d_descriptor, register_nav_mesh_surface_3d_descriptor,
    register_off_mesh_link_descriptor,
};
use crate::off_mesh_link::OffMeshLink;
use crate::resources::NavigationWorld;
use crate::rvo::RvoSimulation;
use crate::systems::{
    apply_config_area_costs_system, nav_debug_draw, nav_mesh_agent_system,
    nav_mesh_obstacle_system, rvo_system,
};

/// Errors reported while installing 3D navigation descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NavigationPluginError {
    #[error(
        "NodeComponentRegistry is missing; add NodePlugin before NavigationPlugin to enable navigation component serialization"
    )]
    MissingNodeComponentRegistry,
}

struct Navigation3DSystemsRegistered;

/// Engine plugin that installs the 3D navigation runtime.
pub struct NavigationPlugin;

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

/// Install the resources, settings, and events shared by 3D and facade plugins.
#[doc(hidden)]
pub fn register_navigation3d_runtime(app: &mut App) {
    app.add_resource(NavigationWorld::new());
    app.add_resource(RvoSimulation::new());
    app.add_resource(NavDebugConfig::default());
    app.add_resource(NavDebugDrawBuffer::new());
    app.register_settings::<NavigationConfig>();
    app.add_event::<OffMeshLinkTraversal>();
}

impl NavigationPlugin {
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

impl Plugin for NavigationPlugin {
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
        register_navigation3d_runtime(app);

        app.schedule.add_system_to_set(
            Phase::EarlyUpdate,
            "NavConfigInit",
            apply_config_area_costs_system,
        );
        app.schedule.add_system_to_set(
            Phase::FixedUpdate,
            "NavObstacleCarve",
            nav_mesh_obstacle_system,
        );
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "NavAgentUpdate", nav_mesh_agent_system);
        app.schedule
            .add_system_to_set(Phase::FixedUpdate, "NavRvoStep", rvo_system);
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "NavObstacleCarve", "NavAgentUpdate");
        app.schedule
            .configure_set_order(Phase::FixedUpdate, "NavAgentUpdate", "NavRvoStep");
        app.schedule
            .add_system_to_set(Phase::PreRender, "NavDebugDraw", nav_debug_draw);
    }
}
