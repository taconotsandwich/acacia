//! Handle lifetime, tile decode/load/unload and cross-tile pathfinding.

use super::{ERROR_INVALID_ARG, ERROR_INVALID_HANDLE, FFI_ERROR, FFI_FALSE, FFI_TRUE};
use acacia_navigation3d_ffi::{
    FfiTileCoord, acacia_nav3d_tile_destroy, acacia_nav3d_tile_from_bytes, acacia_nav3d_tiled_create,
    acacia_nav3d_tiled_destroy, acacia_nav3d_tiled_get_agent_type_id, acacia_nav3d_tiled_get_bounds,
    acacia_nav3d_tiled_get_generation, acacia_nav3d_tiled_get_tile, acacia_nav3d_tiled_get_tile_size,
    acacia_nav3d_tiled_has_streaming_config, acacia_nav3d_tiled_is_loaded, acacia_nav3d_tiled_load_tile,
    acacia_nav3d_tiled_loaded_tile_count, acacia_nav3d_tiled_loaded_tiles, acacia_nav3d_tiled_pending_streaming_tiles,
    acacia_nav3d_tiled_query_create, acacia_nav3d_tiled_query_destroy, acacia_nav3d_tiled_query_find_nearest_poly,
    acacia_nav3d_tiled_query_find_path, acacia_nav3d_tiled_query_get_area_cost, acacia_nav3d_tiled_query_set_area_cost,
    acacia_nav3d_tiled_query_tiles_in_aabb, acacia_nav3d_tiled_set_filesystem_source,
    acacia_nav3d_tiled_set_streaming_policy, acacia_nav3d_tiled_unload_tile,
};
use acacia_scripting_core::error_buffer::peek_last_error;
use acacia_scripting_core::{FfiVec3, StatusCode};

use super::grid_tile_bytes;
use acacia_ffi_abi::Out;

const ZERO: FfiVec3 = FfiVec3 { x: 0.0, y: 0.0, z: 0.0 };

#[test]
fn create_returns_nonzero_handle() {
    let h = acacia_nav3d_tiled_create(10.0, 0);
    assert_ne!(h, 0);
    acacia_nav3d_tiled_destroy(h);
}

#[test]
fn create_rejects_bad_tile_size() {
    let h = acacia_nav3d_tiled_create(0.0, 0);
    assert_eq!(h, 0);
    let h = acacia_nav3d_tiled_create(-1.0, 0);
    assert_eq!(h, 0);
}

#[test]
fn destroy_invalid_handle_is_noop() {
    acacia_nav3d_tiled_destroy(0);
    acacia_nav3d_tiled_destroy(u64::MAX);
    acacia_nav3d_tile_destroy(0);
    acacia_nav3d_tile_destroy(u64::MAX);
}

#[test]
fn unload_missing_tile_returns_false() {
    let h = acacia_nav3d_tiled_create(10.0, 0);
    let removed = acacia_nav3d_tiled_unload_tile(h, 7, 7);
    assert_eq!(removed, FFI_FALSE);
    acacia_nav3d_tiled_destroy(h);
}

#[test]
fn tile_from_bytes_refuses_null_and_empty_blobs() {
    // SAFETY: a null pointer with length 4 is refused before any read.
    let tile = unsafe { acacia_nav3d_tile_from_bytes(std::ptr::null(), 4, Out::null(), Out::null(), Out::null()) };
    assert_eq!(tile, 0);
    assert_eq!(peek_last_error(), "bytes: null pointer with length 4");
    // SAFETY: a null pointer with length zero is an empty buffer.
    let tile = unsafe { acacia_nav3d_tile_from_bytes(std::ptr::null(), 0, Out::null(), Out::null(), Out::null()) };
    assert_eq!(tile, 0);
    assert_eq!(peek_last_error(), "tile blob must not be empty");
    let h = acacia_nav3d_tiled_create(10.0, 0);
    assert_eq!(acacia_nav3d_tiled_load_tile(h, 0, 0, 0, 0), FFI_ERROR);
    assert_eq!(acacia_nav3d_tiled_load_tile(0, 1, 0, 0, 0), FFI_ERROR);
    acacia_nav3d_tiled_destroy(h);
}

#[test]
fn find_path_returns_error_for_invalid_handle() {
    // SAFETY: a zero handle is refused before any out parameter is touched.
    let rc = unsafe {
        acacia_nav3d_tiled_query_find_path(
            0,
            ZERO,
            ZERO,
            std::ptr::null_mut(),
            0,
            Out::null(),
            Out::null(),
            Out::null(),
        )
    };
    assert_eq!(rc, ERROR_INVALID_HANDLE);
}

#[test]
fn find_path_refuses_null_waypoints_with_capacity() {
    let bytes = grid_tile_bytes();
    let h = acacia_nav3d_tiled_create(10.0, 0);
    // SAFETY: `bytes` holds `bytes.len()` readable bytes.
    let tile = unsafe {
        acacia_nav3d_tile_from_bytes(
            bytes.as_ptr(),
            bytes.len() as u32,
            Out::null(),
            Out::null(),
            Out::null(),
        )
    };
    assert_ne!(tile, 0);
    assert_eq!(acacia_nav3d_tiled_load_tile(h, tile, 0, 0, 0), FFI_TRUE);
    acacia_nav3d_tile_destroy(tile);

    let q = acacia_nav3d_tiled_query_create(h);
    assert_ne!(q, 0);
    let mut count = u32::MAX;
    // SAFETY: a null waypoint buffer with capacity 8 is refused before any write.
    let rc = unsafe {
        acacia_nav3d_tiled_query_find_path(
            q,
            ZERO,
            ZERO,
            std::ptr::null_mut(),
            8,
            Out::from(&mut count),
            Out::null(),
            Out::null(),
        )
    };
    assert_eq!(rc, ERROR_INVALID_ARG);
    assert_eq!(peek_last_error(), "out_waypoints: null pointer with length 8");
    assert_eq!(count, u32::MAX);
    acacia_nav3d_tiled_query_destroy(q);
    acacia_nav3d_tiled_destroy(h);
}

/// End-to-end smoke test: build a small grid mesh as one tile, decode via
/// `acacia_nav3d_tile_from_bytes`, load via `acacia_nav3d_tiled_load_tile`,
/// then pathfind.
#[test]
fn load_then_find_path_via_ffi() {
    let bytes = grid_tile_bytes();

    let h = acacia_nav3d_tiled_create(10.0, 0);
    assert_ne!(h, 0);
    let mut x = i32::MIN;
    let mut z = i32::MIN;
    let mut polys = 0_u32;
    // SAFETY: `bytes` holds `bytes.len()` readable bytes.
    let tile = unsafe {
        acacia_nav3d_tile_from_bytes(
            bytes.as_ptr(),
            bytes.len() as u32,
            Out::from(&mut x),
            Out::from(&mut z),
            Out::from(&mut polys),
        )
    };
    assert_ne!(tile, 0);
    assert_eq!((x, z), (0, 0));
    assert!(polys > 0);
    assert_eq!(acacia_nav3d_tiled_load_tile(h, tile, 0, 0, 0), FFI_TRUE);
    acacia_nav3d_tile_destroy(tile);

    let q = acacia_nav3d_tiled_query_create(h);
    assert_ne!(q, 0);
    let mut waypoints = [ZERO; 8];
    let mut count = 0_u32;
    let mut complete = 0_u8;
    let mut length = 0.0_f32;
    // SAFETY: `waypoints` holds `waypoints.len()` writable slots.
    let written = unsafe {
        acacia_nav3d_tiled_query_find_path(
            q,
            FfiVec3 { x: 1.5, y: 0.0, z: 1.5 },
            FfiVec3 { x: 8.5, y: 0.0, z: 8.5 },
            waypoints.as_mut_ptr(),
            waypoints.len() as u32,
            Out::from(&mut count),
            Out::from(&mut complete),
            Out::from(&mut length),
        )
    };
    assert!(written > 0, "path was empty (rc={})", written);
    assert_eq!(count, written as u32);
    assert_eq!(complete, 1);
    assert!(length > 0.0);

    acacia_nav3d_tiled_query_destroy(q);
    let unloaded = acacia_nav3d_tiled_unload_tile(h, 0, 0);
    assert_eq!(unloaded, FFI_TRUE);
    acacia_nav3d_tiled_destroy(h);
}

#[test]
fn tiled_inspectors_and_query_operations_round_trip() {
    let h = acacia_nav3d_tiled_create(10.0, 5);
    assert_ne!(h, 0);

    let mut tile_size = 0.0_f32;
    let mut agent_type_id = 0_u32;
    let mut gen_before = 0_u64;
    let mut count_before = 99_u32;
    assert_eq!(acacia_nav3d_tiled_get_tile_size(h, Out::from(&mut tile_size)), FFI_TRUE);
    assert_eq!(
        acacia_nav3d_tiled_get_agent_type_id(h, Out::from(&mut agent_type_id)),
        FFI_TRUE
    );
    assert_eq!(
        acacia_nav3d_tiled_get_generation(h, Out::from(&mut gen_before)),
        FFI_TRUE
    );
    assert_eq!(
        acacia_nav3d_tiled_loaded_tile_count(h, Out::from(&mut count_before)),
        FFI_TRUE
    );
    assert_eq!(tile_size, 10.0);
    assert_eq!(agent_type_id, 5);
    assert_eq!(gen_before, 1);
    assert_eq!(count_before, 0);
    assert_eq!(acacia_nav3d_tiled_is_loaded(h, 0, 0), FFI_FALSE);
    let mut bmin = ZERO;
    let mut bmax = ZERO;
    assert_eq!(
        acacia_nav3d_tiled_get_bounds(h, Out::from(&mut bmin), Out::from(&mut bmax)),
        FFI_FALSE
    );
    assert_eq!(acacia_nav3d_tiled_has_streaming_config(h), FFI_FALSE);
    let mut pending_required = 99_u32;
    // SAFETY: null buffer with zero capacity queries only the count.
    let pending_st = unsafe {
        acacia_nav3d_tiled_pending_streaming_tiles(h, std::ptr::null_mut(), 0, Out::from(&mut pending_required))
    };
    assert_eq!(pending_st, StatusCode::Ok);
    assert_eq!(pending_required, 0);

    let bytes = grid_tile_bytes();
    // SAFETY: `bytes` holds `bytes.len()` readable bytes.
    let tile = unsafe {
        acacia_nav3d_tile_from_bytes(
            bytes.as_ptr(),
            bytes.len() as u32,
            Out::null(),
            Out::null(),
            Out::null(),
        )
    };
    assert_ne!(tile, 0);
    assert_eq!(acacia_nav3d_tiled_load_tile(h, tile, 0, 0, 0), FFI_TRUE);
    acacia_nav3d_tile_destroy(tile);

    let mut gen_after = 0_u64;
    let mut count_after = 0_u32;
    assert_eq!(
        acacia_nav3d_tiled_get_generation(h, Out::from(&mut gen_after)),
        FFI_TRUE
    );
    assert_eq!(
        acacia_nav3d_tiled_loaded_tile_count(h, Out::from(&mut count_after)),
        FFI_TRUE
    );
    assert_eq!(gen_after, gen_before + 1);
    assert_eq!(count_after, 1);
    assert_eq!(acacia_nav3d_tiled_is_loaded(h, 0, 0), FFI_TRUE);
    assert_eq!(
        acacia_nav3d_tiled_get_bounds(h, Out::from(&mut bmin), Out::from(&mut bmax)),
        FFI_TRUE
    );
    assert!(bmax.x > bmin.x && bmax.z > bmin.z);
    assert!(acacia_nav3d_tiled_set_streaming_policy(h, 0.0, 0.0, 0.0, 10.0, 4));
    assert_eq!(acacia_nav3d_tiled_has_streaming_config(h), FFI_FALSE);
    let dir = std::ffi::CString::new("/tmp/acacia-nav-nonexistent").unwrap();
    // SAFETY: `dir` is a valid NUL-terminated UTF-8 string.
    assert!(unsafe { acacia_nav3d_tiled_set_filesystem_source(h, dir.as_ptr(), std::ptr::null()) });
    assert_eq!(acacia_nav3d_tiled_has_streaming_config(h), FFI_TRUE);

    let mut loaded = [FfiTileCoord { x: -1, z: -1 }; 4];
    let mut required = 0_u32;
    // SAFETY: `loaded` has 4 writable slots.
    let st = unsafe { acacia_nav3d_tiled_loaded_tiles(h, loaded.as_mut_ptr(), 4, Out::from(&mut required)) };
    assert_eq!(st, StatusCode::Ok);
    assert_eq!(required, 1);
    assert_eq!(loaded[0], FfiTileCoord { x: 0, z: 0 });

    let mut fetched_handle = 0_u64;
    let mut fetched_polys = 0_u32;
    assert_eq!(
        acacia_nav3d_tiled_get_tile(h, 0, 0, Out::from(&mut fetched_handle), Out::from(&mut fetched_polys)),
        StatusCode::Ok
    );
    assert_ne!(fetched_handle, 0);
    assert!(fetched_polys > 0);
    acacia_nav3d_tile_destroy(fetched_handle);

    let mut missing_handle = 99_u64;
    assert_eq!(
        acacia_nav3d_tiled_get_tile(h, 9, 9, Out::from(&mut missing_handle), Out::null()),
        StatusCode::Ok
    );
    assert_eq!(missing_handle, 0);

    let mut aabb_coords = [FfiTileCoord { x: -1, z: -1 }; 4];
    let mut aabb_required = 0_u32;
    // SAFETY: `aabb_coords` has 4 writable slots.
    let aabb_st = unsafe {
        acacia_nav3d_tiled_query_tiles_in_aabb(
            h,
            FfiVec3 {
                x: 1.0,
                y: -1.0,
                z: 1.0,
            },
            FfiVec3 { x: 9.0, y: 1.0, z: 9.0 },
            aabb_coords.as_mut_ptr(),
            4,
            Out::from(&mut aabb_required),
        )
    };
    assert_eq!(aabb_st, StatusCode::Ok);
    assert_eq!(aabb_required, 1);
    assert_eq!(aabb_coords[0], FfiTileCoord { x: 0, z: 0 });

    let q1 = acacia_nav3d_tiled_query_create(h);
    let q2 = acacia_nav3d_tiled_query_create(h);
    assert_ne!(q1, 0);
    assert_ne!(q2, 0);
    assert_eq!(acacia_nav3d_tiled_query_set_area_cost(q1, 3, 7.5), FFI_TRUE);
    let mut cost1 = 0.0_f32;
    let mut cost2 = 0.0_f32;
    assert_eq!(
        acacia_nav3d_tiled_query_get_area_cost(q1, 3, Out::from(&mut cost1)),
        FFI_TRUE
    );
    assert_eq!(
        acacia_nav3d_tiled_query_get_area_cost(q2, 3, Out::from(&mut cost2)),
        FFI_TRUE
    );
    assert_eq!(cost1, 7.5);
    assert_eq!(cost2, 1.0);

    let mut nearest_tile = FfiTileCoord { x: -1, z: -1 };
    let mut nearest_poly = u32::MAX;
    let mut nearest_pos = ZERO;
    let mut nearest_distance = f32::NAN;
    let found = acacia_nav3d_tiled_query_find_nearest_poly(
        q1,
        FfiVec3 { x: 5.0, y: 0.5, z: 5.0 },
        FfiVec3 { x: 2.0, y: 4.0, z: 2.0 },
        Out::from(&mut nearest_tile),
        Out::from(&mut nearest_poly),
        Out::from(&mut nearest_pos),
        Out::from(&mut nearest_distance),
    );
    assert_eq!(found, FFI_TRUE);
    assert_eq!(nearest_tile, FfiTileCoord { x: 0, z: 0 });
    assert_ne!(nearest_poly, u32::MAX);
    let apart = [nearest_pos.x - 5.0, nearest_pos.y - 0.5, nearest_pos.z - 5.0];
    let expected = apart.iter().map(|axis| axis * axis).sum::<f32>().sqrt();
    assert!((nearest_distance - expected).abs() < 1e-5, "got {nearest_distance}");

    acacia_nav3d_tiled_query_destroy(q1);
    acacia_nav3d_tiled_query_destroy(q2);
    acacia_nav3d_tiled_destroy(h);
}
