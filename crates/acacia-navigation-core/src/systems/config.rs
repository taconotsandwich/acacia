//! Startup system that pushes [`acacia_navigation::config::NavigationConfig`] area-cost
//! overrides into the navigation world. Runs in `Phase::EarlyUpdate` under
//! the set name `"NavConfigInit"`. The system is idempotent: only the first
//! call (per app instance) actually applies the costs; subsequent ticks
//! are a no-op once the navigation world has marked the costs applied.

use acacia_ecs::system::param::{Res, ResMut};

use crate::resources::NavigationWorld;
use acacia_navigation::config::NavigationConfig;

/// Push the project-level area costs from [`NavigationConfig`] into every
/// [`crate::query::NavMeshQuery3D`] managed by [`NavigationWorld`]. Idempotent:
/// the navigation world records the applied costs so re-running this system
/// (or re-loading a navmesh) keeps them in sync.
pub fn apply_config_area_costs_system(
    config: Res<NavigationConfig>,
    mut nav_world: ResMut<NavigationWorld>,
) {
    // Cheap when the area set is unchanged: `apply_area_costs` writes into
    // the per-query area cost table whose values are already what we'd
    // overwrite. The hashmap is small (project area count) so even running
    // this every tick is sub-microsecond.
    nav_world.apply_area_costs(&config);
}

#[cfg(test)]
#[path = "../tests/systems/config/mod.rs"]
mod tests;
