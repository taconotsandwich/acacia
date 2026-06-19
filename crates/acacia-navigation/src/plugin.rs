//! `NavigationPlugin` wires the navigation runtime into an `App`: registers
//! ECS components, inserts the navigation resources, registers the project
//! settings, schedules the three navigation systems in `Phase::FixedUpdate`
//! with the ordering `NavObstacleCarve -> NavAgentUpdate -> NavRvoStep`,
//! registers the [`OffMeshLinkTraversal`] event, and (if the
//! `NodeComponentRegistry` is available) registers descriptors for the
//! navigation components so they round-trip through `.acacianode` TOML.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;
use acacia_node::NodeComponentRegistry;

use crate::components::{
    NavMeshAgent, NavMeshAgent2D, NavMeshAreaModifier, NavMeshObstacle, NavMeshObstacle2D,
    NavMeshSurface, NavMeshSurface2D,
};
use crate::config::NavigationConfig;
use crate::debug::{NavDebugConfig, NavDebugDrawBuffer};
use crate::events::OffMeshLinkTraversal;
use crate::node_descriptors::{
    register_nav_mesh_agent_2d_descriptor, register_nav_mesh_agent_descriptor,
    register_nav_mesh_area_modifier_descriptor, register_nav_mesh_obstacle_2d_descriptor,
    register_nav_mesh_obstacle_descriptor, register_nav_mesh_surface_2d_descriptor,
    register_nav_mesh_surface_descriptor,
    register_off_mesh_link_descriptor,
};
use crate::off_mesh_link::OffMeshLink;
use crate::resources::NavigationWorld;
use crate::rvo::RvoSimulation;
use crate::systems::{
    apply_config_area_costs_system, nav_debug_draw, nav_mesh_agent_system,
    nav_mesh_obstacle_system, rvo_system,
};

/// Errors reported by [`NavigationPlugin`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavigationPluginError {
    /// The `NodeComponentRegistry` resource is missing -- `NodePlugin` must be
    /// added before `NavigationPlugin` to enable navigation component
    /// serialization. The plugin still installs systems and resources; only
    /// the node-file round-trip is disabled.
    MissingNodeComponentRegistry,
}

impl std::fmt::Display for NavigationPluginError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingNodeComponentRegistry => f.write_str(
                "NodeComponentRegistry is missing; add NodePlugin before NavigationPlugin to enable navigation component serialization",
            ),
        }
    }
}

impl std::error::Error for NavigationPluginError {}

/// Schedule marker type used to gate one-shot plugin registration. Calling
/// `app.add_plugin(NavigationPlugin)` a second time finds the marker already
/// present and short-circuits, preventing duplicate system / event /
/// component / settings entries (which would otherwise run the agent system
/// twice per tick and silently double agent motion).
struct NavigationSystemsRegistered;

/// Engine plugin that installs the navigation runtime.
pub struct NavigationPlugin;

impl NavigationPlugin {
    /// Register the navigation component descriptors with the
    /// `NodeComponentRegistry`. The registry is created if it does not yet
    /// exist, mirroring the physics-plugin pattern: this lets gameplay code
    /// register navigation before adding `NodePlugin` without losing the
    /// descriptors.
    pub fn try_register_node_components(app: &mut App) -> Result<(), NavigationPluginError> {
        if app.world.get_resource::<NodeComponentRegistry>().is_none() {
            app.world.insert_resource(NodeComponentRegistry::new());
        }
        let registry = app
            .world
            .get_resource_mut::<NodeComponentRegistry>()
            .ok_or(NavigationPluginError::MissingNodeComponentRegistry)?;
        register_nav_mesh_surface_descriptor(registry);
        register_nav_mesh_surface_2d_descriptor(registry);
        register_nav_mesh_agent_descriptor(registry);
        register_nav_mesh_agent_2d_descriptor(registry);
        register_nav_mesh_obstacle_descriptor(registry);
        register_nav_mesh_obstacle_2d_descriptor(registry);
        register_nav_mesh_area_modifier_descriptor(registry);
        register_off_mesh_link_descriptor(registry);
        Ok(())
    }
}

impl Plugin for NavigationPlugin {
    fn build(&self, app: &mut App) {
        // Guard against duplicate plugin installation. Without this an
        // `app.add_plugin(NavigationPlugin)` called twice would push every
        // navigation system into its set a second time and the FixedUpdate
        // tick would run the agent + RVO + obstacle systems twice, silently
        // doubling agent motion. Other plugins in the codebase (audio) use
        // the same marker pattern.
        if !app.schedule.insert_marker::<NavigationSystemsRegistered>() {
            return;
        }

        // ECS components.
        app.world
            .register_component::<NavMeshSurface>("NavMeshSurface");
        app.world
            .register_component::<NavMeshSurface2D>("NavMeshSurface2D");
        app.world.register_component::<NavMeshAgent>("NavMeshAgent");
        app.world
            .register_component::<NavMeshAgent2D>("NavMeshAgent2D");
        app.world
            .register_component::<NavMeshObstacle>("NavMeshObstacle");
        app.world
            .register_component::<NavMeshObstacle2D>("NavMeshObstacle2D");
        app.world
            .register_component::<NavMeshAreaModifier>("NavMeshAreaModifier");
        app.world.register_component::<OffMeshLink>("OffMeshLink");

        // Node-file descriptors. Mirrors the physics-plugin pattern: if the
        // registry is absent we log a warning but keep the rest of the
        // plugin functional.
        if let Err(err) = Self::try_register_node_components(app) {
            tracing::warn!("{err}");
        }

        // Resources.
        app.add_resource(NavigationWorld::new());
        app.add_resource(RvoSimulation::new());
        // Debug-draw scaffolding consumed by the (future) editor overlay.
        // Mirrors the physics-plugin convention.
        app.add_resource(NavDebugConfig::default());
        app.add_resource(NavDebugDrawBuffer::new());

        // Project settings.
        app.register_settings::<NavigationConfig>();

        // Events. Off-mesh link traversal is fired by the agent system when
        // an agent arrives at the start of an authored link.
        app.add_event::<OffMeshLinkTraversal>();

        // Apply project-level navigation area costs every EarlyUpdate so a
        // late-loaded navmesh still picks them up. Idempotent.
        app.schedule.add_system_to_set(
            Phase::EarlyUpdate,
            "NavConfigInit",
            apply_config_area_costs_system,
        );

        // Systems in FixedUpdate, ordered:
        //   NavObstacleCarve -> NavAgentUpdate -> NavRvoStep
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

        // Debug-draw system runs in PreRender after the FixedUpdate
        // navigation work has produced fresh paths and velocities. Matches
        // the placement of `physics_debug_draw` in the physics plugin.
        app.schedule
            .add_system_to_set(Phase::PreRender, "NavDebugDraw", nav_debug_draw);
    }
}
