//! The navigation domain's C ABI surface.
//!
//! Minimal FFI for [`crate::TiledNavMesh3D`]. Exposes the small surface needed
//! for a script-side host to drive a tiled navmesh: create a container, stream
//! tile blobs in/out, pathfind across the loaded set, and register the
//! container with the world's [`crate::NavigationWorld`] so dimension-owned
//! agents pathfind against it.
//!
//! Tiled navmesh instances are tracked in a process-global registry keyed
//! by an opaque `u64` handle so the C# side can hold a single integer
//! reference. The registry uses a [`std::sync::Mutex`] for thread safety;
//! lookups are short-lived so contention is negligible. Each entry owns an
//! `Arc<TiledNavMeshQuery3D>` so finds are cheap and lock-free outside the
//! registry boundary.
//!
//! Registration with the engine's [`crate::NavigationWorld`] shares the same
//! `Arc<TiledNavMesh3D>` as the handle registry, so tile load/unload events
//! on either side are visible to ECS agents without re-registration. The
//! [`crate::TiledNavMesh3D`] generation counter drives per-agent path
//! invalidation.
//!
//! The table at the bottom of this module is what keeps the symbols alive
//! through a link that would otherwise garbage-collect them.

/// The status code for an argument the entry point cannot act on.
///
/// These codes are the managed contract, mirrored in
/// `dotnet/Acacia/Engine/TiledNavMesh3D.cs`, so they are public rather than
/// private to the modules that return them.
pub const ERROR_INVALID_ARG: i32 = -2;
/// The status code for a call made without an installed world pointer.
pub const ERROR_NO_WORLD: i32 = -3;
/// The status code for a handle that names no live registry entry.
pub const ERROR_INVALID_HANDLE: i32 = -4;
/// The status code for an asynchronous path request that has not completed.
pub const ERROR_PENDING: i32 = -5;
/// The status code for a caller buffer too small to hold the full result,
/// which is still counted into the caller's out-parameter.
pub const TRUNCATED: i32 = -1;
/// The `false` of the `u8`-returning entry points.
pub const FFI_FALSE: u8 = 0;
/// The `true` of the `u8`-returning entry points.
pub const FFI_TRUE: u8 = 1;
/// The value `u8`-returning entry points return when they cannot answer.
///
/// `0` and `1` are the honest answers, so failures need a third value; the
/// managed side reads anything else as "the call failed, read the error
/// buffer".
pub const FFI_ERROR: u8 = 255;

pub fn ffi_bool(value: bool) -> u8 {
    if value { FFI_TRUE } else { FFI_FALSE }
}

pub mod managed;
use managed::bake::{
    acacia_nav_bake_tiled_copy_bytes, acacia_nav_bake_tiled_count, acacia_nav_bake_tiled_destroy,
    acacia_nav_bake_tiled_get_tile,
};
use managed::path::{
    acacia_nav_find_path, acacia_nav_find_path_async, acacia_nav_get_area_cost,
    acacia_nav_is_reachable, acacia_nav_path_handle_destroy, acacia_nav_path_handle_is_complete,
    acacia_nav_path_handle_try_take, acacia_nav_raycast, acacia_nav_sample_position,
    acacia_nav_set_area_cost,
};

mod navigation_builder;
use navigation_builder::{
    acacia_nav_builder_add_area_modifier, acacia_nav_builder_add_obstacle_box,
    acacia_nav_builder_add_obstacle_capsule, acacia_nav_builder_add_off_mesh_link,
    acacia_nav_builder_add_surface, acacia_nav_builder_bake_tiled, acacia_nav_builder_clear,
    acacia_nav_builder_create, acacia_nav_builder_destroy,
};

mod navigation_debug;
use navigation_debug::{
    acacia_nav_debug_get_flags, acacia_nav_debug_get_overlay_alpha, acacia_nav_debug_get_stats,
    acacia_nav_debug_loaded_agent_types, acacia_nav_debug_set_enabled, acacia_nav_debug_set_flags,
    acacia_nav_debug_set_overlay_alpha,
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

acacia_scripting_core::domain_ffi_exports! {
    domain: "navigation",
    exports: [
        acacia_nav_world_register_tiled,
        acacia_nav_world_unregister_tiled,
        acacia_nav_find_path,
        acacia_nav_find_path_async,
        acacia_nav_path_handle_is_complete,
        acacia_nav_path_handle_try_take,
        acacia_nav_path_handle_destroy,
        acacia_nav_sample_position,
        acacia_nav_raycast,
        acacia_nav_is_reachable,
        acacia_nav_set_area_cost,
        acacia_nav_get_area_cost,
        acacia_nav_bake_tiled_count,
        acacia_nav_bake_tiled_get_tile,
        acacia_nav_bake_tiled_copy_bytes,
        acacia_nav_bake_tiled_destroy,
        acacia_nav_builder_create,
        acacia_nav_builder_destroy,
        acacia_nav_builder_clear,
        acacia_nav_builder_add_surface,
        acacia_nav_builder_add_obstacle_box,
        acacia_nav_builder_add_obstacle_capsule,
        acacia_nav_builder_add_area_modifier,
        acacia_nav_builder_add_off_mesh_link,
        acacia_nav_builder_bake_tiled,
        acacia_nav_debug_set_enabled,
        acacia_nav_debug_set_flags,
        acacia_nav_debug_get_flags,
        acacia_nav_debug_set_overlay_alpha,
        acacia_nav_debug_get_overlay_alpha,
        acacia_nav_debug_loaded_agent_types,
        acacia_nav_debug_get_stats,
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

pub fn register() {
    retain_domain_ffi_exports();
}

#[cfg(test)]
#[path = "tests/ffi/builder.rs"]
mod builder_tests;

#[cfg(test)]
#[path = "tests/ffi/debug.rs"]
mod debug_tests;

#[cfg(test)]
#[path = "tests/ffi/managed.rs"]
mod managed_tests;
