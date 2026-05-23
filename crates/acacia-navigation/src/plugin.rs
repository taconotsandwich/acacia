//! `NavigationPlugin` wires the navigation runtime into an `App`: registers
//! ECS components, inserts the navigation resources, registers the project
//! settings, and schedules the three foundation stub systems in
//! `Phase::FixedUpdate` with the ordering `NavObstacleCarve ->
//! NavAgentUpdate -> NavRvoStep`.

use acacia_app::{App, Plugin};
use acacia_ecs::Phase;

use crate::components::{NavMeshAgent, NavMeshObstacle, NavMeshSurface};
use crate::config::NavigationConfig;
use crate::off_mesh_link::OffMeshLink;
use crate::resources::NavigationWorld;
use crate::rvo::RvoSimulation;
use crate::systems::{nav_mesh_agent_system, nav_mesh_obstacle_system, rvo_system};

/// Engine plugin that installs the navigation runtime.
pub struct NavigationPlugin;

impl Plugin for NavigationPlugin {
    fn build(&self, app: &mut App) {
        // ECS components.
        app.world
            .register_component::<NavMeshSurface>("NavMeshSurface");
        app.world.register_component::<NavMeshAgent>("NavMeshAgent");
        app.world
            .register_component::<NavMeshObstacle>("NavMeshObstacle");
        app.world.register_component::<OffMeshLink>("OffMeshLink");

        // Resources.
        app.add_resource(NavigationWorld::new());
        app.add_resource(RvoSimulation::new());

        // Project settings.
        app.register_settings::<NavigationConfig>();

        // Foundation stub systems scheduled in FixedUpdate. The set names and
        // ordering form the public contract that fan-out branches will fill in.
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
    }
}
