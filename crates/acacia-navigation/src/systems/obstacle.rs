//! Dynamic obstacle carving system. Foundation stub; filled in by the
//! obstacle-carving fan-out branch.

use acacia_ecs::system::param::ResMut;

use crate::resources::NavigationWorld;

/// Reads `NavMeshObstacle` components, expands the obstacle footprint by the
/// agent radius, and updates the carved navmesh variants in
/// [`NavigationWorld`].
///
/// Foundation stub: parameters are accepted to match the system signature
/// expected by the schedule; the body is intentionally empty.
pub fn nav_mesh_obstacle_system(_world: ResMut<NavigationWorld>) {
    // Foundation stub: real carving is implemented in the obstacle-carving branch.
}
