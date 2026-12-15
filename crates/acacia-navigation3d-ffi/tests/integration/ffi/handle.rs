//! Handle lifetime, tile decode/load/unload and cross-tile pathfinding.

use super::{ERROR_INVALID_ARG, ERROR_INVALID_HANDLE, FFI_ERROR, FFI_FALSE, FFI_TRUE};
use acacia_navigation3d_ffi::{
    acacia_nav3d_tile_destroy, acacia_nav3d_tile_from_bytes, acacia_nav3d_tiled_create, acacia_nav3d_tiled_destroy,
    acacia_nav3d_tiled_find_path, acacia_nav3d_tiled_load_tile, acacia_nav3d_tiled_unload_tile,
};
use acacia_scripting_core::FfiVec3;
use acacia_scripting_core::error_buffer::peek_last_error;

use super::grid_tile_bytes;
use acacia_scripting_core::abi::Out;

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
        acacia_nav3d_tiled_find_path(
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

    let mut count = u32::MAX;
    // SAFETY: a null waypoint buffer with capacity 8 is refused before any write.
    let rc = unsafe {
        acacia_nav3d_tiled_find_path(
            h,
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

    let mut waypoints = [ZERO; 8];
    let mut count = 0_u32;
    let mut complete = 0_u8;
    let mut length = 0.0_f32;
    // SAFETY: `waypoints` holds `waypoints.len()` writable slots.
    let written = unsafe {
        acacia_nav3d_tiled_find_path(
            h,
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

    let unloaded = acacia_nav3d_tiled_unload_tile(h, 0, 0);
    assert_eq!(unloaded, FFI_TRUE);
    acacia_nav3d_tiled_destroy(h);
}
