//! The bake/free helpers the managed test suite uses as tile fixtures.

use acacia_navigation_core::ffi::{
    acacia_tiled_nav_bake_test_grid_tile, acacia_tiled_nav_create, acacia_tiled_nav_destroy,
    acacia_tiled_nav_find_path, acacia_tiled_nav_free_test_bytes,
    acacia_tiled_nav_load_tile_from_bytes,
};
use acacia_scripting_core::FfiVec3;

/// Round-trip the test bake helper: it must return a non-empty buffer
/// that decodes back into the tiled navmesh.
#[test]
fn bake_test_grid_tile_loads_into_tiled_nav() {
    unsafe {
        let mut len: u32 = 0;
        let ptr = acacia_tiled_nav_bake_test_grid_tile(0, 0, &mut len);
        assert!(!ptr.is_null());
        assert!(len > 0);

        let h = acacia_tiled_nav_create(10.0, 0);
        assert_ne!(h, 0);
        let rc = acacia_tiled_nav_load_tile_from_bytes(h, ptr, len);
        assert!(rc >= 0, "load failed: {}", rc);

        // Cleanup
        acacia_tiled_nav_destroy(h);
        acacia_tiled_nav_free_test_bytes(ptr, len);
    }
}

/// Two adjacent tiles produced by the bake helper must support a path
/// that crosses the tile boundary.
#[test]
fn bake_test_grid_tile_supports_cross_tile_path() {
    unsafe {
        let mut len0: u32 = 0;
        let p0 = acacia_tiled_nav_bake_test_grid_tile(0, 0, &mut len0);
        let mut len1: u32 = 0;
        let p1 = acacia_tiled_nav_bake_test_grid_tile(1, 0, &mut len1);
        assert!(!p0.is_null() && !p1.is_null());

        let h = acacia_tiled_nav_create(10.0, 0);
        assert!(acacia_tiled_nav_load_tile_from_bytes(h, p0, len0) >= 0);
        assert!(acacia_tiled_nav_load_tile_from_bytes(h, p1, len1) >= 0);

        let mut waypoints = [FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }; 64];
        let mut count: u32 = 0;
        let mut complete: u8 = 0;
        let mut length: f32 = 0.0;
        let rc = acacia_tiled_nav_find_path(
            h,
            FfiVec3 {
                x: 1.5,
                y: 0.0,
                z: 5.0,
            },
            FfiVec3 {
                x: 18.5,
                y: 0.0,
                z: 5.0,
            },
            waypoints.as_mut_ptr(),
            waypoints.len() as u32,
            &mut count,
            &mut complete,
            &mut length,
        );
        assert!(rc > 0, "cross-tile path failed: rc={}", rc);
        assert_eq!(complete, 1);
        assert!(length > 10.0);

        acacia_tiled_nav_destroy(h);
        acacia_tiled_nav_free_test_bytes(p0, len0);
        acacia_tiled_nav_free_test_bytes(p1, len1);
    }
}

#[test]
fn free_test_bytes_handles_null_and_zero_safely() {
    unsafe {
        acacia_tiled_nav_free_test_bytes(std::ptr::null_mut(), 0);
        acacia_tiled_nav_free_test_bytes(std::ptr::null_mut(), 42);
    }
}
