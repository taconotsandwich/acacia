//! System that copies the shared [`NavAreaCosts`] into the navigation world.
//! Runs in `Phase::EarlyUpdate` under the set name `"NavConfigInit"`, after
//! the shared system that applies the project settings, and copies only when
//! the cost tables changed since the last copy.

use acacia_ecs::system::param::{Res, ResMut};
use acacia_navigation::area_costs::NavAreaCosts;

use crate::resources::NavigationWorld3D;

/// Copy the shared area costs into every [`crate::query::NavMeshQuery3D`]
/// managed by [`NavigationWorld3D`] when their generation changed.
pub fn sync_area_costs_system_3d(costs: Res<NavAreaCosts>, mut nav_world: ResMut<NavigationWorld3D>) {
    if acacia_navigation::engine::area_costs_generation(&nav_world.area_costs)
        != acacia_navigation::engine::area_costs_generation(&costs)
    {
        nav_world.sync_area_costs(&costs);
    }
}

#[cfg(test)]
#[path = "../tests/systems/config/mod.rs"]
mod tests;
