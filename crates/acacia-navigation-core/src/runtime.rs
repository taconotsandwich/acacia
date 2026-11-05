//! Shared navigation runtime installation and schedule names.

use acacia_app::App;
use acacia_ecs::Phase;

use crate::config::NavigationConfig;
use crate::debug::{NavDebugConfig, NavDebugDrawBuffer};
use crate::events::OffMeshLinkTraversal;
use crate::resources::NavigationWorld;
use crate::rvo::RvoSimulation;
use crate::systems::{
    NavigationObstacleObservations, apply_config_area_costs_system,
    apply_navigation_obstacles_system, nav_debug_draw, reset_navigation_obstacles_system,
    rvo_step_system,
};

pub const NAV_CONFIG_INIT_SET: &str = "NavConfigInit";
pub const NAV_OBSTACLE_CARVE_SET: &str = "NavObstacleCarve";
pub const NAV_AGENT_UPDATE_SET: &str = "NavAgentUpdate";
pub const NAV_RVO_STEP_SET: &str = "NavRvoStep";
pub const NAV_DEBUG_DRAW_SET: &str = "NavDebugDraw";

struct NavigationRuntimeInstalled;

const NAV_OBSTACLE_RESET_SET: &str = "NavObstacleReset";
const NAV_OBSTACLE_APPLY_SET: &str = "NavObstacleApply";

/// Errors reported while installing dimension-owned navigation descriptors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NavigationPluginError {
    #[error(
        "NodeComponentRegistry is unavailable while installing navigation component serialization"
    )]
    MissingNodeComponentRegistry,
}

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
    app.schedule
        .add_system_to_set(Phase::PreRender, NAV_DEBUG_DRAW_SET, nav_debug_draw);
}
