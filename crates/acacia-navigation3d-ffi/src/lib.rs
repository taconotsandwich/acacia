mod query;
pub use query::{
    FfiNavMeshHit3D, FfiNavRaycastHit3D, acacia_nav3d_find_path, acacia_nav3d_find_path_async,
    acacia_nav3d_is_reachable, acacia_nav3d_path_handle_destroy, acacia_nav3d_path_handle_is_complete,
    acacia_nav3d_path_handle_try_take, acacia_nav3d_raycast, acacia_nav3d_sample_position,
};

mod agent;
pub use agent::{
    FfiOffMeshLinkData, acacia_nav_agent3d_complete_off_mesh_link, acacia_nav_agent3d_get,
    acacia_nav_agent3d_get_current_off_mesh_link, acacia_nav_agent3d_get_current_off_mesh_link_tag,
    acacia_nav_agent3d_get_desired_velocity, acacia_nav_agent3d_get_destination,
    acacia_nav_agent3d_get_last_tiled_generation, acacia_nav_agent3d_get_path, acacia_nav_agent3d_get_path_generation,
    acacia_nav_agent3d_get_velocity, acacia_nav_agent3d_has_path, acacia_nav_agent3d_has_reached,
    acacia_nav_agent3d_is_on_off_mesh_link, acacia_nav_agent3d_move_by, acacia_nav_agent3d_path_pending,
    acacia_nav_agent3d_remaining_distance, acacia_nav_agent3d_reset_path, acacia_nav_agent3d_set,
    acacia_nav_agent3d_set_destination, acacia_nav_agent3d_warp,
};

mod component_probe;

mod obstacle;
pub use obstacle::{FfiNavMeshObstacle3D, acacia_nav_obstacle3d_get, acacia_nav_obstacle3d_set};

mod off_mesh_link;
pub use off_mesh_link::{acacia_nav_off_mesh_link_get, acacia_nav_off_mesh_link_get_tag, acacia_nav_off_mesh_link_set};

mod surface;
pub use surface::{
    acacia_nav_surface3d_get, acacia_nav_surface3d_get_agent_types, acacia_nav_surface3d_set,
    acacia_nav_surface3d_set_agent_types,
};

mod bake_error;
pub use bake_error::acacia_nav3d_bake_last_error;

mod bake_tiled;
pub use bake_tiled::{
    FfiNavMeshBakeSettings3D, acacia_nav3d_bake_tiled_copy_bytes, acacia_nav3d_bake_tiled_count,
    acacia_nav3d_bake_tiled_destroy, acacia_nav3d_bake_tiled_get_tile,
};

mod navigation_builder;
pub use navigation_builder::{
    acacia_nav3d_bake_handle_destroy, acacia_nav3d_bake_handle_is_complete, acacia_nav3d_bake_handle_try_take,
    acacia_nav3d_builder_add_area_modifier, acacia_nav3d_builder_add_obstacle, acacia_nav3d_builder_add_off_mesh_link,
    acacia_nav3d_builder_add_surface, acacia_nav3d_builder_bake, acacia_nav3d_builder_bake_async,
    acacia_nav3d_builder_bake_tiled, acacia_nav3d_builder_clear, acacia_nav3d_builder_create,
    acacia_nav3d_builder_destroy, acacia_nav3d_builder_rebake_region, acacia_nav3d_builder_set_progress_callback,
};

mod navigation_debug;
pub use navigation_debug::{FfiNavMeshStats3D, acacia_nav3d_get_stats, acacia_nav3d_loaded_agent_types};

mod handle;
mod registry;
pub use handle::{
    FfiTileCoord, acacia_nav3d_tile_destroy, acacia_nav3d_tile_from_bytes, acacia_nav3d_tiled_create,
    acacia_nav3d_tiled_destroy, acacia_nav3d_tiled_get_agent_type_id, acacia_nav3d_tiled_get_bounds,
    acacia_nav3d_tiled_get_generation, acacia_nav3d_tiled_get_tile, acacia_nav3d_tiled_get_tile_size,
    acacia_nav3d_tiled_has_streaming_config, acacia_nav3d_tiled_is_loaded, acacia_nav3d_tiled_load_tile,
    acacia_nav3d_tiled_loaded_tile_count, acacia_nav3d_tiled_loaded_tiles, acacia_nav3d_tiled_pending_streaming_tiles,
    acacia_nav3d_tiled_query_create, acacia_nav3d_tiled_query_destroy, acacia_nav3d_tiled_query_find_nearest_poly,
    acacia_nav3d_tiled_query_find_path, acacia_nav3d_tiled_query_get_area_cost, acacia_nav3d_tiled_query_set_area_cost,
    acacia_nav3d_tiled_query_tiles_in_aabb, acacia_nav3d_tiled_unload_tile,
};

mod streaming;
pub use streaming::{
    acacia_nav3d_tiled_set_filesystem_source, acacia_nav3d_tiled_set_streaming_policy,
    acacia_nav3d_tiled_set_streaming_policy_with_retry, acacia_nav3d_tiled_tick_streaming,
};

mod world;
pub use world::{acacia_nav3d_world_register_tiled, acacia_nav3d_world_unregister_tiled};

#[cfg(feature = "test-fixtures")]
mod test_fixtures;
#[cfg(feature = "test-fixtures")]
pub use test_fixtures::{acacia_nav3d_tiled_bake_test_grid_tile, acacia_nav3d_tiled_free_test_bytes};

pub fn register() {
    struct Package;
    acacia_scripting_ffi::ffi::component_probe::register_component_probe::<Package>(component_probe::exists);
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

        acacia_nav_agent3d_get,
        acacia_nav_agent3d_set,
        acacia_nav_obstacle3d_get,
        acacia_nav_obstacle3d_set,
        acacia_nav_surface3d_get,
        acacia_nav_surface3d_set,
        acacia_nav_surface3d_get_agent_types,
        acacia_nav_surface3d_set_agent_types,
        acacia_nav_off_mesh_link_get,
        acacia_nav_off_mesh_link_get_tag,
        acacia_nav_off_mesh_link_set,
        acacia_nav_agent3d_set_destination,
        acacia_nav_agent3d_reset_path,
        acacia_nav_agent3d_move_by,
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
        acacia_nav_agent3d_get_path_generation,
        acacia_nav_agent3d_get_last_tiled_generation,
        acacia_nav3d_world_register_tiled,
        acacia_nav3d_world_unregister_tiled,
        acacia_nav3d_bake_tiled_count,
        acacia_nav3d_bake_tiled_get_tile,
        acacia_nav3d_bake_tiled_copy_bytes,
        acacia_nav3d_bake_tiled_destroy,
        acacia_nav3d_builder_create,
        acacia_nav3d_builder_destroy,
        acacia_nav3d_builder_clear,
        acacia_nav3d_builder_add_surface,
        acacia_nav3d_builder_add_obstacle,
        acacia_nav3d_builder_add_area_modifier,
        acacia_nav3d_builder_add_off_mesh_link,
        acacia_nav3d_builder_set_progress_callback,
        acacia_nav3d_builder_bake,
        acacia_nav3d_builder_bake_async,
        acacia_nav3d_bake_handle_is_complete,
        acacia_nav3d_bake_handle_try_take,
        acacia_nav3d_bake_handle_destroy,
        acacia_nav3d_bake_last_error,
        acacia_nav3d_builder_rebake_region,
        acacia_nav3d_builder_bake_tiled,
        acacia_nav3d_loaded_agent_types,
        acacia_nav3d_get_stats,
        #[cfg(feature = "test-fixtures")]
        acacia_nav3d_tiled_bake_test_grid_tile,
        acacia_nav3d_tile_from_bytes,
        acacia_nav3d_tile_destroy,
        acacia_nav3d_tiled_create,
        acacia_nav3d_tiled_destroy,
        acacia_nav3d_tiled_get_tile_size,
        acacia_nav3d_tiled_get_agent_type_id,
        acacia_nav3d_tiled_get_generation,
        acacia_nav3d_tiled_loaded_tile_count,
        acacia_nav3d_tiled_loaded_tiles,
        acacia_nav3d_tiled_is_loaded,
        acacia_nav3d_tiled_get_tile,
        acacia_nav3d_tiled_query_tiles_in_aabb,
        acacia_nav3d_tiled_get_bounds,
        acacia_nav3d_tiled_has_streaming_config,
        acacia_nav3d_tiled_pending_streaming_tiles,
        acacia_nav3d_tiled_query_create,
        acacia_nav3d_tiled_query_destroy,
        acacia_nav3d_tiled_query_set_area_cost,
        acacia_nav3d_tiled_query_get_area_cost,
        acacia_nav3d_tiled_query_find_nearest_poly,
        acacia_nav3d_tiled_query_find_path,
        #[cfg(feature = "test-fixtures")]
        acacia_nav3d_tiled_free_test_bytes,
        acacia_nav3d_tiled_load_tile,
        acacia_nav3d_tiled_set_filesystem_source,
        acacia_nav3d_tiled_set_streaming_policy,
        acacia_nav3d_tiled_set_streaming_policy_with_retry,
        acacia_nav3d_tiled_tick_streaming,
        acacia_nav3d_tiled_unload_tile,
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
