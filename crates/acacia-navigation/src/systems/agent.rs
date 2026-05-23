//! Agent steering system. Foundation stub; filled in by the ecs-systems
//! fan-out branch.

use acacia_app::Time;
use acacia_ecs::system::param::Res;

use crate::resources::NavigationWorld;

/// Updates agent paths, steers each agent toward its next waypoint, and
/// publishes a preferred velocity into the RVO simulation.
///
/// Foundation stub: parameters are accepted to match the system signature
/// expected by the schedule; the body is intentionally empty.
pub fn nav_mesh_agent_system(_world: Res<NavigationWorld>, _time: Res<Time>) {
    // Foundation stub: real steering is implemented in the ecs-systems branch.
}
