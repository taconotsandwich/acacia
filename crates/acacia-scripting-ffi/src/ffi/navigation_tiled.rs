//! Minimal FFI for [`acacia_navigation::TiledNavMesh`]. Exposes the small
//! surface needed for a script-side host to drive a tiled navmesh: create a
//! container, stream tile blobs in/out, pathfind across the loaded set, and
//! register the container with the world's [`NavigationWorld`] so spawned
//! [`acacia_navigation::NavMeshAgent`]s pathfind against it.
//!
//! Tiled navmesh instances are tracked in a process-global registry keyed
//! by an opaque `u64` handle so the C# side can hold a single integer
//! reference. The registry uses a [`Mutex`] for thread safety; lookups are
//! short-lived so contention is negligible. Each entry owns an
//! `Arc<TiledNavMeshQuery>` so finds are cheap and lock-free outside the
//! registry boundary.
//!
//! Registration with the engine's [`NavigationWorld`] shares the same
//! `Arc<TiledNavMesh>` as the handle registry, so tile load/unload events
//! on either side are visible to ECS agents without re-registration. The
//! [`TiledNavMesh`] generation counter drives per-agent path invalidation.

/// Status codes mirror the existing navigation FFI conventions.
const ERROR_INVALID_ARG: i32 = -2;
const ERROR_INVALID_HANDLE: i32 = -4;
const TRUNCATED: i32 = -1;
const FFI_FALSE: u8 = 0;
const FFI_TRUE: u8 = 1;
const FFI_ERROR: u8 = 255;

fn ffi_bool(value: bool) -> u8 {
    if value {
        FFI_TRUE
    } else {
        FFI_FALSE
    }
}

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

mod test_fixtures;
pub use test_fixtures::{
    acacia_test_world_install, acacia_test_world_uninstall, acacia_tiled_nav_bake_test_grid_tile,
    acacia_tiled_nav_free_test_bytes,
};

#[cfg(test)]
mod tests;
