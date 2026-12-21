use acacia_ecs::system::param::{Res, ResMut};
use acacia_navigation::area_costs::NavAreaCosts;

use crate::world::NavigationWorld2D;

/// Copy the shared area costs into every query of [`NavigationWorld2D`] when
/// their generation changed. Runs in `Phase::EarlyUpdate` under
/// `"NavConfigInit"`, after the shared system that applies the settings.
pub fn sync_area_costs_system_2d(costs: Res<NavAreaCosts>, mut nav_world: ResMut<NavigationWorld2D>) {
    if acacia_navigation::engine::area_costs_generation(&nav_world.area_costs)
        != acacia_navigation::engine::area_costs_generation(&costs)
    {
        nav_world.sync_area_costs(&costs);
    }
}
