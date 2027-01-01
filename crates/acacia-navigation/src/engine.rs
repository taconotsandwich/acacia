//! Engine-internal helpers and validated mutation primitives for navigation.

use crate::agent_type::NavAgentTypeId;
use crate::area::{MAX_AREAS, NavAreaId};
use crate::area_costs::{AreaCostError, NavAreaCosts};
use crate::debug::{NavDebugConfig, NavDebugFlags};
use crate::path::{NavPath, NavPoint};
use crate::settings::NavigationSettings;

/// Construct [`NavAreaCosts`] from project settings.
pub fn area_costs_from_config(config: &NavigationSettings) -> NavAreaCosts {
    NavAreaCosts::from_config(config)
}

/// Read the full area-cost table for `agent_type`.
pub fn area_costs_for_agent(costs: &NavAreaCosts, agent_type: NavAgentTypeId) -> &[f32; MAX_AREAS] {
    costs.costs(agent_type)
}

/// Return the monotonic generation counter of `costs`.
pub fn area_costs_generation(costs: &NavAreaCosts) -> u64 {
    costs.generation()
}

/// The area of a polygon or source that stores it as a number. A number from
/// [`MAX_AREAS`] up has no cost of its own and reads as not walkable.
pub fn stored_area(index: u8) -> NavAreaId {
    NavAreaId::new(index).unwrap_or(NavAreaId::NOT_WALKABLE)
}

/// Whether [`NavAreaCosts`] and the tiled queries take `cost`.
pub fn check_area_cost(cost: f32) -> Result<(), AreaCostError> {
    if !cost.is_finite() || cost < 0.0 {
        return Err(AreaCostError::InvalidCost);
    }
    Ok(())
}

/// Write a previously validated area cost into `costs`.
pub fn apply_set_area_cost(costs: &mut NavAreaCosts, agent_type: NavAgentTypeId, area: NavAreaId, cost: f32) {
    costs.set_unchecked(agent_type, area, cost);
}

/// A path through `waypoints`, complete when it ends at `requested_goal`.
pub fn nav_path_from_waypoints<V: NavPoint>(waypoints: Vec<V>, requested_goal: V) -> NavPath<V> {
    NavPath::from_waypoints(waypoints, requested_goal)
}

/// A path of parts the path search has worked out itself.
pub fn nav_path<V: NavPoint>(waypoints: Vec<V>, is_complete: bool, total_length: f32) -> NavPath<V> {
    NavPath::new(waypoints, is_complete, total_length)
}

/// Validate and clamp a navigation debug overlay alpha value.
pub fn check_nav_debug_overlay_alpha(alpha: f32) -> Result<f32, &'static str> {
    if !alpha.is_finite() {
        return Err("overlay alpha must be finite");
    }
    Ok(alpha.clamp(0.0, 1.0))
}

/// Enable or disable the navigation debug overlay.
pub fn apply_nav_debug_enabled(config: &mut NavDebugConfig, enabled: bool) {
    config.enabled = enabled;
}

/// Replace the active navigation debug overlay flags.
pub fn apply_nav_debug_flags(config: &mut NavDebugConfig, flags: NavDebugFlags) {
    config.flags = flags;
}

/// Set a previously validated and clamped navigation debug overlay alpha.
pub fn apply_nav_debug_overlay_alpha(config: &mut NavDebugConfig, alpha: f32) {
    config.overlay_alpha = alpha;
}
