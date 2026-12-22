//! Engine-internal helpers and validated mutation primitives for navigation.

use crate::agent_type::NavAgentTypeId;
use crate::area::{MAX_AREAS, NavAreaId};
pub use crate::area_costs::AreaCostError;
use crate::area_costs::NavAreaCosts;
use crate::debug::{NavDebugConfig, NavDebugFlags};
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

/// Validate an area index and traversal cost before writing [`NavAreaCosts`].
pub fn check_set_area_cost(area: NavAreaId, cost: f32) -> Result<(), AreaCostError> {
    if usize::from(area.0) >= MAX_AREAS {
        return Err(AreaCostError::AreaOutOfRange);
    }
    if !cost.is_finite() || cost < 0.0 {
        return Err(AreaCostError::InvalidCost);
    }
    Ok(())
}

/// Write a previously validated area cost into `costs`.
pub fn apply_set_area_cost(costs: &mut NavAreaCosts, agent_type: NavAgentTypeId, area: NavAreaId, cost: f32) {
    costs.set_unchecked(agent_type, area, cost);
}

/// Validate and override one area's cost for one agent type.
pub fn set_area_cost(
    costs: &mut NavAreaCosts,
    agent_type: NavAgentTypeId,
    area: NavAreaId,
    cost: f32,
) -> Result<(), AreaCostError> {
    check_set_area_cost(area, cost)?;
    apply_set_area_cost(costs, agent_type, area, cost);
    Ok(())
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
