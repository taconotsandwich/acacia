//! FFI bridge for navigation debug controls and runtime stats. Mirrors
//! `crates/acacia-bindgen/api/navigation_debug.toml`. Used by the
//! (future) editor host to drive the navigation overlay and the
//! Navigation window's loaded-navmesh table.

use acacia_navigation::{NavDebugConfig, NavDebugFlags, NavigationWorld};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{FfiVec3, StatusCode};

/// FFI-safe mirror of [`acacia_navigation::NavMeshStats`]. Matches the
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

#[no_mangle]
pub extern "C" fn acacia_nav_debug_set_enabled(enabled: u8) -> StatusCode {
    match with_world_mut(|world| match world.get_resource_mut::<NavDebugConfig>() {
        Some(config) => {
            config.enabled = enabled != 0;
            StatusCode::Ok
        }
        None => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_nav_debug_set_flags(flags: u32) -> StatusCode {
    match with_world_mut(|world| match world.get_resource_mut::<NavDebugConfig>() {
        Some(config) => {
            config.flags = NavDebugFlags::from_bits_truncate(flags);
            StatusCode::Ok
        }
        None => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn acacia_nav_debug_get_flags(out_flags: *mut u32) -> StatusCode {
    if out_flags.is_null() {
        set_last_error("out_flags must not be null");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| match world.get_resource::<NavDebugConfig>() {
        Some(config) => {
            unsafe { *out_flags = config.flags.bits() };
            StatusCode::Ok
        }
        None => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_nav_debug_set_overlay_alpha(alpha: f32) -> StatusCode {
    if !alpha.is_finite() {
        set_last_error("overlay alpha must be finite");
        return StatusCode::InternalError;
    }
    match with_world_mut(|world| match world.get_resource_mut::<NavDebugConfig>() {
        Some(config) => {
            config.overlay_alpha = alpha.clamp(0.0, 1.0);
            StatusCode::Ok
        }
        None => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub unsafe extern "C" fn acacia_nav_debug_get_overlay_alpha(out_alpha: *mut f32) -> StatusCode {
    if out_alpha.is_null() {
        set_last_error("out_alpha must not be null");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| match world.get_resource::<NavDebugConfig>() {
        Some(config) => {
            unsafe { *out_alpha = config.overlay_alpha };
            StatusCode::Ok
        }
        None => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Copy the loaded navmesh agent type ids into the caller's buffer.
///
/// Returns the number of ids written when the buffer was large enough,
/// or `-(total)` (a negative count) when truncated, so the caller can
/// grow and retry. Returns `0` when no navmesh is loaded.
///
/// # Safety
///
/// `out_ids` must point to a writable region of at least `out_capacity`
/// `u32` elements, or be null when `out_capacity == 0`.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_debug_loaded_agent_types(
    out_ids: *mut u32,
    out_capacity: u32,
) -> i32 {
    let ids = match with_world(|world| {
        world
            .get_resource::<NavigationWorld>()
            .map(|nav| nav.loaded_agent_types())
    }) {
        Some(Some(ids)) => ids,
        Some(None) => {
            set_last_error("NavigationWorld resource not found");
            return -3;
        }
        None => {
            set_last_error("no world pointer set");
            return -3;
        }
    };
    let total = ids.len() as u32;
    if out_capacity < total {
        return -(total as i32);
    }
    if !out_ids.is_null() {
        for (i, id) in ids.iter().enumerate() {
            unsafe { *out_ids.add(i) = *id };
        }
    }
    total as i32
}

/// Read the navmesh statistics for the navmesh loaded for `agent_type_id`.
///
/// Returns `1` and fills `*out_stats` when the agent type has a loaded
/// navmesh, `0` otherwise.
///
/// # Safety
///
/// `out_stats` must be writable for `sizeof(FfiNavMeshStats)` bytes, or
/// null (in which case `0` is always returned).
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_debug_get_stats(
    agent_type_id: u32,
    out_stats: *mut FfiNavMeshStats,
) -> u8 {
    if out_stats.is_null() {
        return 0;
    }
    let stats = match with_world(|world| {
        world
            .get_resource::<NavigationWorld>()
            .and_then(|nav| nav.navmesh_stats(agent_type_id))
    }) {
        Some(Some(stats)) => stats,
        Some(None) => return 0,
        None => {
            set_last_error("no world pointer set");
            return 255;
        }
    };
    unsafe {
        *out_stats = FfiNavMeshStats {
            estimated_bytes: stats.estimated_bytes,
            vertex_count: stats.vertex_count,
            polygon_count: stats.polygon_count,
            off_mesh_link_count: stats.off_mesh_link_count,
            _padding: 0,
            bounds_min: FfiVec3 {
                x: stats.bounds_min.x,
                y: stats.bounds_min.y,
                z: stats.bounds_min.z,
            },
            bounds_max: FfiVec3 {
                x: stats.bounds_max.x,
                y: stats.bounds_max.y,
                z: stats.bounds_max.z,
            },
        };
    }
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_navigation::area::AREA_WALKABLE;
    use acacia_navigation::navmesh::{NavMesh, NavMeshPolygon};
    use acacia_navigation::{NavBvh, NavDebugDrawBuffer, NavigationWorld};
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
    use glam::Vec3;

    fn simple_navmesh() -> NavMesh {
        let vertices = vec![
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        let mut poly = NavMeshPolygon::default();
        poly.vertex_indices[..3].copy_from_slice(&[0, 1, 2]);
        poly.vertex_count = 3;
        poly.area = AREA_WALKABLE;
        let polys = vec![poly];
        let areas = vec![AREA_WALKABLE];
        let bvh = NavBvh::build(&polys, &vertices);
        let mut mesh = NavMesh::new(0);
        mesh.set_for_test(vertices, polys, areas, bvh);
        mesh
    }

    fn world_with_nav(agent_type_id: u32) -> World {
        let mut world = World::new();
        let mut nav = NavigationWorld::new();
        nav.load_navmesh(agent_type_id, simple_navmesh());
        world.insert_resource(nav);
        world.insert_resource(NavDebugConfig::default());
        world.insert_resource(NavDebugDrawBuffer::new());
        world
    }

    #[test]
    fn set_enabled_no_world_returns_error() {
        clear_world_ptr();
        let status = acacia_nav_debug_set_enabled(1);
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn set_enabled_round_trips() {
        let mut world = world_with_nav(0);
        set_world_ptr(&mut world as *mut World);

        assert!(!world.resource::<NavDebugConfig>().enabled);

        let status = acacia_nav_debug_set_enabled(1);
        assert_eq!(status, StatusCode::Ok);
        assert!(world.resource::<NavDebugConfig>().enabled);

        let status = acacia_nav_debug_set_enabled(0);
        assert_eq!(status, StatusCode::Ok);
        assert!(!world.resource::<NavDebugConfig>().enabled);

        clear_world_ptr();
    }

    #[test]
    fn set_get_flags_round_trips() {
        let mut world = world_with_nav(0);
        set_world_ptr(&mut world as *mut World);

        let bits = (NavDebugFlags::WALKABLE_POLYGONS | NavDebugFlags::AGENT_PATHS).bits();
        let status = acacia_nav_debug_set_flags(bits);
        assert_eq!(status, StatusCode::Ok);
        let mut out = 0u32;
        let status = unsafe { acacia_nav_debug_get_flags(&mut out as *mut u32) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(out, bits);

        clear_world_ptr();
    }

    #[test]
    fn set_get_overlay_alpha_clamps_to_unit_range() {
        let mut world = world_with_nav(0);
        set_world_ptr(&mut world as *mut World);

        assert_eq!(acacia_nav_debug_set_overlay_alpha(2.0), StatusCode::Ok);
        let mut alpha = 0.0f32;
        let status = unsafe { acacia_nav_debug_get_overlay_alpha(&mut alpha as *mut f32) };
        assert_eq!(status, StatusCode::Ok);
        assert!((alpha - 1.0).abs() < 1e-5);

        assert_eq!(acacia_nav_debug_set_overlay_alpha(-1.0), StatusCode::Ok);
        let status = unsafe { acacia_nav_debug_get_overlay_alpha(&mut alpha as *mut f32) };
        assert_eq!(status, StatusCode::Ok);
        assert!((alpha - 0.0).abs() < 1e-5);

        clear_world_ptr();
    }

    #[test]
    fn loaded_agent_types_returns_count_and_writes_buffer() {
        let mut world = world_with_nav(7);
        set_world_ptr(&mut world as *mut World);

        let mut buf = [0u32; 4];
        let written = unsafe { acacia_nav_debug_loaded_agent_types(buf.as_mut_ptr(), 4) };
        assert_eq!(written, 1);
        assert_eq!(buf[0], 7);

        clear_world_ptr();
    }

    #[test]
    fn loaded_agent_types_truncated_returns_negative_count() {
        let mut world = world_with_nav(7);
        let nav = world.resource_mut::<NavigationWorld>();
        nav.load_navmesh(8, simple_navmesh());
        nav.load_navmesh(9, simple_navmesh());
        set_world_ptr(&mut world as *mut World);

        let mut buf = [0u32; 1];
        let written = unsafe { acacia_nav_debug_loaded_agent_types(buf.as_mut_ptr(), 1) };
        assert_eq!(written, -3, "negative count signals truncation");

        clear_world_ptr();
    }

    #[test]
    fn get_stats_populates_struct() {
        let mut world = world_with_nav(0);
        set_world_ptr(&mut world as *mut World);

        let mut stats = FfiNavMeshStats {
            estimated_bytes: 0,
            vertex_count: 0,
            polygon_count: 0,
            off_mesh_link_count: 0,
            _padding: 0,
            bounds_min: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            bounds_max: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        };
        let ok = unsafe { acacia_nav_debug_get_stats(0, &mut stats as *mut _) };
        assert_eq!(ok, 1);
        assert_eq!(stats.polygon_count, 1);
        assert_eq!(stats.vertex_count, 3);

        clear_world_ptr();
    }

    #[test]
    fn get_stats_unknown_agent_returns_zero() {
        let mut world = world_with_nav(0);
        set_world_ptr(&mut world as *mut World);

        let mut stats = FfiNavMeshStats {
            estimated_bytes: 0,
            vertex_count: 99,
            polygon_count: 0,
            off_mesh_link_count: 0,
            _padding: 0,
            bounds_min: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            bounds_max: FfiVec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        };
        let ok = unsafe { acacia_nav_debug_get_stats(99, &mut stats as *mut _) };
        assert_eq!(ok, 0);
        // Buffer was not overwritten.
        assert_eq!(stats.vertex_count, 99);

        clear_world_ptr();
    }

    #[test]
    fn ffi_nav_mesh_stats_layout_matches_bindgen() {
        // Size: u64 + 4*u32 + 2*Vec3 = 8 + 16 + 24 = 48; align 8 due to u64.
        assert_eq!(std::mem::size_of::<FfiNavMeshStats>(), 48);
        assert_eq!(std::mem::align_of::<FfiNavMeshStats>(), 8);
    }
}
