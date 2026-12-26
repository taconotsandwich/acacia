//! Navigation world installation: the world, avoidance and obstacle runtime
//! on top of the shared navigation runtime.

use acacia_app::App;
use acacia_ecs::Phase;
use acacia_navigation::runtime::{
    NAV_AGENT_UPDATE_SET, NAV_CONFIG_INIT_SET, NAV_DEBUG_DRAW_SET, NAV_OBSTACLE_CARVE_SET, NAV_RVO_STEP_SET,
    install_navigation_runtime,
};

use crate::events::OffMeshLinkTraversal;
use crate::obstacle::{
    NavigationObstacleObservations, apply_navigation_obstacles_system, reset_navigation_obstacles_system,
};
use crate::resources::{Avoidance3D, NavigationWorld3D};
use crate::settings::NavigationSettings3D;
use crate::systems::{
    CHECK_EMPTY_NAV_SURFACES_3D_SET, auto_bake_system_3d, nav_debug_draw_nav_mesh_3d, rvo_step_system_3d,
    sync_area_costs_system_3d, warn_empty_nav_mesh_surfaces_3d_system,
};

struct NavigationWorldInstalled;

const NAV_AUTO_BAKE_SET: &str = "NavAutoBake3D";
const NAV_OBSTACLE_RESET_SET: &str = "NavObstacleReset";
const NAV_OBSTACLE_APPLY_SET: &str = "NavObstacleApply";

/// Install the shared navigation runtime, then the navigation world, its
/// resources, events and systems, exactly once.
pub(crate) fn install_navigation_world(app: &mut App) {
    install_navigation_runtime(app);
    if !app.schedule.insert_marker::<NavigationWorldInstalled>() {
        return;
    }

    app.register_settings::<NavigationSettings3D>();
    app.add_resource(NavigationWorld3D::new());
    app.add_resource(Avoidance3D::default());
    app.add_resource(NavigationObstacleObservations::default());
    app.add_event::<OffMeshLinkTraversal>();

    // Added after the shared config system, so the world copies the costs
    // the settings wrote in the same tick.
    app.schedule
        .add_system_to_set(Phase::EarlyUpdate, NAV_CONFIG_INIT_SET, sync_area_costs_system_3d);
    app.schedule
        .add_exclusive_system_to_set(Phase::FixedUpdate, NAV_AUTO_BAKE_SET, auto_bake_system_3d);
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
        .add_system_to_set(Phase::FixedUpdate, NAV_RVO_STEP_SET, rvo_step_system_3d);
    app.schedule
        .configure_set_order(Phase::FixedUpdate, NAV_AUTO_BAKE_SET, NAV_OBSTACLE_RESET_SET);
    app.schedule
        .configure_set_order(Phase::FixedUpdate, NAV_OBSTACLE_RESET_SET, NAV_OBSTACLE_CARVE_SET);
    app.schedule
        .configure_set_order(Phase::FixedUpdate, NAV_OBSTACLE_CARVE_SET, NAV_OBSTACLE_APPLY_SET);
    app.schedule
        .configure_set_order(Phase::FixedUpdate, NAV_OBSTACLE_APPLY_SET, NAV_AGENT_UPDATE_SET);
    // The shared installer put the clear system first in this set.
    app.schedule
        .add_system_to_set(Phase::PreRender, NAV_DEBUG_DRAW_SET, nav_debug_draw_nav_mesh_3d);
    app.schedule.add_exclusive_system_to_set(
        Phase::PreRender,
        CHECK_EMPTY_NAV_SURFACES_3D_SET,
        warn_empty_nav_mesh_surfaces_3d_system,
    );
}
