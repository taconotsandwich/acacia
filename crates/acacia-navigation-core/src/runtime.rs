//! Shared navigation runtime installation.

use acacia_app::App;
use acacia_ecs::Phase;
use acacia_navigation::config::NavigationConfig;
use acacia_navigation::debug::{NavDebugConfig, NavDebugDrawBuffer, clear_nav_debug_draw};
use acacia_navigation::runtime::{
    NAV_AGENT_UPDATE_SET, NAV_CONFIG_INIT_SET, NAV_DEBUG_DRAW_SET, NAV_OBSTACLE_CARVE_SET,
    NAV_RVO_STEP_SET,
};
use acacia_navigation::rvo::RvoSimulation;

use crate::events::OffMeshLinkTraversal;
use crate::resources::NavigationWorld;
use crate::systems::{
    NavigationObstacleObservations, apply_config_area_costs_system,
    apply_navigation_obstacles_system, nav_debug_draw, reset_navigation_obstacles_system,
    rvo_step_system,
};

struct NavigationRuntimeInstalled;

const NAV_OBSTACLE_RESET_SET: &str = "NavObstacleReset";
const NAV_OBSTACLE_APPLY_SET: &str = "NavObstacleApply";

/// Install shared resources, events, settings, and systems exactly once.
pub fn install_navigation_runtime(app: &mut App) {
    if !app.schedule.insert_marker::<NavigationRuntimeInstalled>() {
        return;
    }

    app.add_resource(NavigationWorld::new());
    app.add_resource(RvoSimulation::new());
    app.add_resource(NavigationObstacleObservations::default());
    app.add_resource(NavDebugConfig::default());
    app.add_resource(NavDebugDrawBuffer::new());
    app.register_settings::<NavigationConfig>();
    app.add_event::<OffMeshLinkTraversal>();

    app.schedule.add_system_to_set(
        Phase::EarlyUpdate,
        NAV_CONFIG_INIT_SET,
        apply_config_area_costs_system,
    );
    app.schedule.add_system_to_set(
        Phase::FixedUpdate,
        NAV_OBSTACLE_RESET_SET,
        reset_navigation_obstacles_system,
    );
    app.schedule.add_system_to_set(
        Phase::FixedUpdate,
        NAV_OBSTACLE_APPLY_SET,
        apply_navigation_obstacles_system,
    );
    app.schedule
        .add_system_to_set(Phase::FixedUpdate, NAV_RVO_STEP_SET, rvo_step_system);
    app.schedule.configure_set_order(
        Phase::FixedUpdate,
        NAV_OBSTACLE_RESET_SET,
        NAV_OBSTACLE_CARVE_SET,
    );
    app.schedule.configure_set_order(
        Phase::FixedUpdate,
        NAV_OBSTACLE_CARVE_SET,
        NAV_OBSTACLE_APPLY_SET,
    );
    app.schedule.configure_set_order(
        Phase::FixedUpdate,
        NAV_OBSTACLE_APPLY_SET,
        NAV_AGENT_UPDATE_SET,
    );
    app.schedule
        .configure_set_order(Phase::FixedUpdate, NAV_AGENT_UPDATE_SET, NAV_RVO_STEP_SET);
    // The clear system goes in first: systems in one set run in insertion
    // order, so every producer added after it draws into an empty buffer.
    app.schedule
        .add_system_to_set(Phase::PreRender, NAV_DEBUG_DRAW_SET, clear_nav_debug_draw);
    app.schedule
        .add_system_to_set(Phase::PreRender, NAV_DEBUG_DRAW_SET, nav_debug_draw);
}
