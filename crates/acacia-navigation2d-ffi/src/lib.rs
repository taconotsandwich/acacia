mod agent;
pub use agent::{
    acacia_nav_agent2d_get, acacia_nav_agent2d_get_desired_velocity, acacia_nav_agent2d_get_destination,
    acacia_nav_agent2d_get_path, acacia_nav_agent2d_get_path_generation, acacia_nav_agent2d_get_velocity,
    acacia_nav_agent2d_has_path, acacia_nav_agent2d_has_reached, acacia_nav_agent2d_move_by,
    acacia_nav_agent2d_path_pending, acacia_nav_agent2d_remaining_distance, acacia_nav_agent2d_reset_path,
    acacia_nav_agent2d_set, acacia_nav_agent2d_set_destination, acacia_nav_agent2d_warp,
};

mod component_probe;

mod obstacle;
pub use obstacle::{FfiNavMeshObstacle2D, acacia_nav_obstacle2d_get, acacia_nav_obstacle2d_set};

mod surface;
pub use surface::{
    acacia_nav_surface2d_get, acacia_nav_surface2d_get_agent_types, acacia_nav_surface2d_get_outline,
    acacia_nav_surface2d_set, acacia_nav_surface2d_set_agent_types, acacia_nav_surface2d_set_outline,
};

mod query;
pub use query::{
    FfiNavMeshHit2D, FfiNavRaycastHit2D, acacia_nav2d_find_path, acacia_nav2d_find_path_async,
    acacia_nav2d_is_reachable, acacia_nav2d_path_handle_destroy, acacia_nav2d_path_handle_is_complete,
    acacia_nav2d_path_handle_try_take, acacia_nav2d_raycast, acacia_nav2d_sample_position,
};

mod bake_error;
pub use bake_error::acacia_nav2d_bake_last_error;

mod builder;
pub use builder::{
    FfiNavMeshBakeSettings2D, acacia_nav2d_bake_scene, acacia_nav2d_builder_add_obstacle_box,
    acacia_nav2d_builder_add_obstacle_circle, acacia_nav2d_builder_add_obstacle_polygon,
    acacia_nav2d_builder_add_obstacle_polyline, acacia_nav2d_builder_add_outline, acacia_nav2d_builder_add_sources,
    acacia_nav2d_builder_bake, acacia_nav2d_builder_clear, acacia_nav2d_builder_create, acacia_nav2d_builder_destroy,
};

mod navigation_debug;
pub use navigation_debug::{FfiNavMeshStats2D, acacia_nav2d_get_stats, acacia_nav2d_loaded_agent_types};

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe::exists);
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-navigation2d-ffi",
    exports: [
        acacia_nav_agent2d_get,
        acacia_nav_agent2d_set,
        acacia_nav_obstacle2d_get,
        acacia_nav_obstacle2d_set,
        acacia_nav_surface2d_get,
        acacia_nav_surface2d_set,
        acacia_nav_surface2d_get_agent_types,
        acacia_nav_surface2d_set_agent_types,
        acacia_nav_surface2d_get_outline,
        acacia_nav_surface2d_set_outline,
        acacia_nav_agent2d_set_destination,
        acacia_nav_agent2d_reset_path,
        acacia_nav_agent2d_move_by,
        acacia_nav_agent2d_warp,
        acacia_nav_agent2d_get_velocity,
        acacia_nav_agent2d_get_desired_velocity,
        acacia_nav_agent2d_has_path,
        acacia_nav_agent2d_path_pending,
        acacia_nav_agent2d_has_reached,
        acacia_nav_agent2d_get_destination,
        acacia_nav_agent2d_remaining_distance,
        acacia_nav_agent2d_get_path,
        acacia_nav_agent2d_get_path_generation,
        acacia_nav2d_find_path,
        acacia_nav2d_find_path_async,
        acacia_nav2d_path_handle_is_complete,
        acacia_nav2d_path_handle_try_take,
        acacia_nav2d_path_handle_destroy,
        acacia_nav2d_sample_position,
        acacia_nav2d_raycast,
        acacia_nav2d_is_reachable,
        acacia_nav2d_builder_create,
        acacia_nav2d_builder_destroy,
        acacia_nav2d_builder_clear,
        acacia_nav2d_builder_add_outline,
        acacia_nav2d_builder_add_obstacle_circle,
        acacia_nav2d_builder_add_obstacle_box,
        acacia_nav2d_builder_add_obstacle_polygon,
        acacia_nav2d_builder_add_obstacle_polyline,
        acacia_nav2d_builder_add_sources,
        acacia_nav2d_builder_bake,
        acacia_nav2d_bake_scene,
        acacia_nav2d_bake_last_error,
        acacia_nav2d_loaded_agent_types,
        acacia_nav2d_get_stats,
    ],
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;
