//! Schedule set names shared by the navigation runtimes, the installer for
//! what both dimensions share, and the error they report while installing.

use acacia_app::App;
use acacia_ecs::Phase;

use crate::area_costs::{NavAreaCosts, apply_config_area_costs_system};
use crate::config::NavigationConfig;
use crate::debug::{NavDebugConfig, NavDebugDrawBuffer, clear_nav_debug_draw};

pub const NAV_CONFIG_INIT_SET: &str = "NavConfigInit";
pub const NAV_OBSTACLE_CARVE_SET: &str = "NavObstacleCarve";
pub const NAV_AGENT_UPDATE_SET: &str = "NavAgentUpdate";
pub const NAV_RVO_STEP_SET: &str = "NavRvoStep";
pub const NAV_DEBUG_DRAW_SET: &str = "NavDebugDraw";

/// Errors reported while installing dimension-owned navigation descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NavigationPluginError {
    #[error(
        "NodeComponentRegistry is unavailable while installing navigation component serialization"
    )]
    MissingNodeComponentRegistry,
}

struct NavigationRuntimeInstalled;

/// Install the settings, area costs, debug config and buffer, their systems
/// and the set order, exactly once per app.
pub fn install_navigation_runtime(app: &mut App) {
    if !app.schedule.insert_marker::<NavigationRuntimeInstalled>() {
        return;
    }

    app.register_settings::<NavigationConfig>();
    app.add_resource(NavAreaCosts::default());
    app.add_resource(NavDebugConfig::default());
    app.add_resource(NavDebugDrawBuffer::new());

    app.schedule.add_system_to_set(
        Phase::EarlyUpdate,
        NAV_CONFIG_INIT_SET,
        apply_config_area_costs_system,
    );
    app.schedule.configure_set_order(
        Phase::FixedUpdate,
        NAV_OBSTACLE_CARVE_SET,
        NAV_AGENT_UPDATE_SET,
    );
    app.schedule
        .configure_set_order(Phase::FixedUpdate, NAV_AGENT_UPDATE_SET, NAV_RVO_STEP_SET);
    // The clear system goes in first: systems in one set run in insertion
    // order, so every producer added after it draws into an empty buffer.
    app.schedule
        .add_system_to_set(Phase::PreRender, NAV_DEBUG_DRAW_SET, clear_nav_debug_draw);
}

#[cfg(test)]
#[path = "tests/runtime/mod.rs"]
mod tests;
