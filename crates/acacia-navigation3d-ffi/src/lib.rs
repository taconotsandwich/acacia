mod managed;
pub use managed::FfiNavMeshHit3D;
mod query;
pub use query::{
    acacia_nav3d_find_path, acacia_nav3d_find_path_async, acacia_nav3d_is_reachable,
    acacia_nav3d_path_handle_destroy, acacia_nav3d_path_handle_is_complete,
    acacia_nav3d_path_handle_try_take, acacia_nav3d_raycast, acacia_nav3d_sample_position,
};
mod status;

mod agent;
pub use agent::{
    FfiOffMeshLinkData, acacia_nav_agent3d_complete_off_mesh_link,
    acacia_nav_agent3d_get_current_off_mesh_link, acacia_nav_agent3d_get_current_off_mesh_link_tag,
    acacia_nav_agent3d_get_desired_velocity, acacia_nav_agent3d_get_destination,
    acacia_nav_agent3d_get_path, acacia_nav_agent3d_get_velocity, acacia_nav_agent3d_has_path,
    acacia_nav_agent3d_has_reached, acacia_nav_agent3d_is_on_off_mesh_link,
    acacia_nav_agent3d_move, acacia_nav_agent3d_path_pending,
    acacia_nav_agent3d_remaining_distance, acacia_nav_agent3d_reset_path,
    acacia_nav_agent3d_set_destination, acacia_nav_agent3d_warp,
};

mod component_probe;

mod bake_tiled;
pub use bake_tiled::{
    FfiNavMeshBakeSettings3D, acacia_nav_bake_tiled_copy_bytes, acacia_nav_bake_tiled_count,
    acacia_nav_bake_tiled_destroy, acacia_nav_bake_tiled_get_tile,
};

mod navigation_builder;
pub use navigation_builder::{
    acacia_nav3d_builder_add_area_modifier, acacia_nav3d_builder_add_obstacle_box,
    acacia_nav3d_builder_add_obstacle_cylinder, acacia_nav3d_builder_add_off_mesh_link,
    acacia_nav3d_builder_add_surface, acacia_nav3d_builder_bake_tiled, acacia_nav3d_builder_clear,
    acacia_nav3d_builder_create, acacia_nav3d_builder_destroy,
};

mod navigation_debug;
pub use navigation_debug::{
    FfiNavMeshStats3D, acacia_nav3d_debug_get_stats, acacia_nav3d_debug_loaded_agent_types,
};

mod handle;
mod registry;
pub use handle::{
    acacia_tiled_nav_create, acacia_tiled_nav_destroy, acacia_tiled_nav_find_path,
    acacia_tiled_nav_load_tile_from_bytes, acacia_tiled_nav_unload_tile,
};

mod streaming;
pub use streaming::{
    acacia_tiled_nav_set_filesystem_source, acacia_tiled_nav_set_streaming_policy,
    acacia_tiled_nav_set_streaming_policy_with_retry, acacia_tiled_nav_tick_streaming,
};

mod world;
pub use world::{acacia_nav_world_register_tiled, acacia_nav_world_unregister_tiled};

#[cfg(feature = "test-fixtures")]
mod test_fixtures;
#[cfg(feature = "test-fixtures")]
pub use test_fixtures::{
    acacia_test_world_install, acacia_test_world_register_component, acacia_test_world_uninstall,
    acacia_tiled_nav_bake_test_grid_tile, acacia_tiled_nav_free_test_bytes,
};

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(
        component_probe::exists,
    );
    retain_domain_ffi_exports();
}

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-navigation3d-ffi",
    exports: [
        acacia_nav3d_find_path,
        acacia_nav3d_find_path_async,
        acacia_nav3d_is_reachable,
        acacia_nav3d_path_handle_destroy,
        acacia_nav3d_path_handle_is_complete,
        acacia_nav3d_path_handle_try_take,
        acacia_nav3d_raycast,
        acacia_nav3d_sample_position,

        acacia_nav_agent3d_set_destination,
        acacia_nav_agent3d_reset_path,
        acacia_nav_agent3d_move,
        acacia_nav_agent3d_warp,
        acacia_nav_agent3d_complete_off_mesh_link,
        acacia_nav_agent3d_get_velocity,
        acacia_nav_agent3d_get_desired_velocity,
        acacia_nav_agent3d_has_path,
        acacia_nav_agent3d_path_pending,
        acacia_nav_agent3d_is_on_off_mesh_link,
        acacia_nav_agent3d_get_current_off_mesh_link,
        acacia_nav_agent3d_get_current_off_mesh_link_tag,
        acacia_nav_agent3d_has_reached,
        acacia_nav_agent3d_get_destination,
        acacia_nav_agent3d_remaining_distance,
        acacia_nav_agent3d_get_path,
        acacia_nav_world_register_tiled,
        acacia_nav_world_unregister_tiled,
        acacia_nav_bake_tiled_count,
        acacia_nav_bake_tiled_get_tile,
        acacia_nav_bake_tiled_copy_bytes,
        acacia_nav_bake_tiled_destroy,
        acacia_nav3d_builder_create,
        acacia_nav3d_builder_destroy,
        acacia_nav3d_builder_clear,
        acacia_nav3d_builder_add_surface,
        acacia_nav3d_builder_add_obstacle_box,
        acacia_nav3d_builder_add_obstacle_cylinder,
        acacia_nav3d_builder_add_area_modifier,
        acacia_nav3d_builder_add_off_mesh_link,
        acacia_nav3d_builder_bake_tiled,
        acacia_nav3d_debug_loaded_agent_types,
        acacia_nav3d_debug_get_stats,
        #[cfg(feature = "test-fixtures")]
        acacia_test_world_install,
        #[cfg(feature = "test-fixtures")]
        acacia_test_world_register_component,
        #[cfg(feature = "test-fixtures")]
        acacia_test_world_uninstall,
        #[cfg(feature = "test-fixtures")]
        acacia_tiled_nav_bake_test_grid_tile,
        acacia_tiled_nav_create,
        acacia_tiled_nav_destroy,
        acacia_tiled_nav_find_path,
        #[cfg(feature = "test-fixtures")]
        acacia_tiled_nav_free_test_bytes,
        acacia_tiled_nav_load_tile_from_bytes,
        acacia_tiled_nav_set_filesystem_source,
        acacia_tiled_nav_set_streaming_policy,
        acacia_tiled_nav_set_streaming_policy_with_retry,
        acacia_tiled_nav_tick_streaming,
        acacia_tiled_nav_unload_tile,
    ],
}

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/bake_tiled.rs"]
mod bake_tiled_tests;

#[cfg(test)]
#[path = "tests/navigation_builder.rs"]
mod navigation_builder_tests;

#[cfg(test)]
#[path = "tests/navigation_debug.rs"]
mod navigation_debug_tests;

#[cfg(test)]
#[path = "tests/managed.rs"]
mod managed_tests;
