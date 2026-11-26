//! The navigation domain's C ABI surface shared by both dimensions.
//!
//! The path queries, the area-cost pair and the debug-config exports that the
//! 2D and the 3D managed APIs both call, plus the status codes and helpers the
//! dimension FFI crates build on. The tiled navmesh, builder, tiled bake and
//! debug-stats exports are 3D-only and live in `acacia-navigation3d-ffi`.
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
use managed::path::{
    acacia_nav_find_path, acacia_nav_find_path_async, acacia_nav_get_area_cost,
    acacia_nav_is_reachable, acacia_nav_path_handle_destroy, acacia_nav_path_handle_is_complete,
    acacia_nav_path_handle_try_take, acacia_nav_raycast, acacia_nav_sample_position,
    acacia_nav_set_area_cost,
};

mod navigation_debug;
use navigation_debug::{
    acacia_nav_debug_get_flags, acacia_nav_debug_get_overlay_alpha, acacia_nav_debug_set_enabled,
    acacia_nav_debug_set_flags, acacia_nav_debug_set_overlay_alpha,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "navigation",
    exports: [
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
        acacia_nav_debug_set_enabled,
        acacia_nav_debug_set_flags,
        acacia_nav_debug_get_flags,
        acacia_nav_debug_set_overlay_alpha,
        acacia_nav_debug_get_overlay_alpha,
    ],
}

pub fn register() {
    retain_domain_ffi_exports();
}

#[cfg(test)]
#[path = "tests/ffi/debug.rs"]
mod debug_tests;

#[cfg(test)]
#[path = "tests/ffi/managed.rs"]
mod managed_tests;
