//! FFI bridge for navigation debug controls and runtime stats. Mirrors
//! `crates/acacia-bindgen/api/navigation_debug.toml`. Used by the
//! (future) editor host to drive the navigation overlay and the
//! Navigation window's loaded-navmesh table.

use acacia_scripting_core::FfiVec3;

/// FFI-safe mirror of [`acacia_navigation_core::NavMeshStats3D`]. Matches the
/// `NavMeshStatsFfi` shape declared in
/// `crates/acacia-bindgen/api/navigation_debug.toml`; bindgen's layout
/// assertions verify the wire format against this Rust struct.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FfiNavMeshStats {
    pub estimated_bytes: u64,
    pub vertex_count: u32,
    pub polygon_count: u32,
    pub off_mesh_link_count: u32,
    pub _padding: u32,
    pub bounds_min: FfiVec3,
    pub bounds_max: FfiVec3,
}

mod config;
pub use config::{
    acacia_nav_debug_get_flags, acacia_nav_debug_get_overlay_alpha, acacia_nav_debug_set_enabled,
    acacia_nav_debug_set_flags, acacia_nav_debug_set_overlay_alpha,
};

mod stats;
pub use stats::{acacia_nav_debug_get_stats, acacia_nav_debug_loaded_agent_types};

#[cfg(test)]
#[path = "../tests/ffi/navigation_debug/mod.rs"]
mod tests;
