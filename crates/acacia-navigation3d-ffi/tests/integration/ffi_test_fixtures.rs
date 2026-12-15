//! The bake/free helpers and the transient world the managed test suite uses
//! as fixtures.

use acacia_navigation_ffi::status::FFI_TRUE;
use acacia_navigation3d::NavigationWorld3D;
use acacia_navigation3d_ffi::{
    acacia_nav3d_tile_destroy, acacia_nav3d_tile_from_bytes, acacia_nav3d_tiled_bake_test_grid_tile,
    acacia_nav3d_tiled_create, acacia_nav3d_tiled_destroy, acacia_nav3d_tiled_free_test_bytes,
    acacia_nav3d_tiled_load_tile, acacia_nav3d_tiled_query_create, acacia_nav3d_tiled_query_destroy,
    acacia_nav3d_tiled_query_find_path, acacia_test_world_install, acacia_test_world_uninstall,
};
use acacia_scripting_core::FfiVec3;
use acacia_scripting_core::abi::{Out, out_value};
use acacia_scripting_core::ffi::access::read_world;

/// Bakes the test grid tile at `(x, z)` and returns its pointer and length.
fn bake(x: i32, z: i32) -> (*mut u8, u32) {
    out_value(|out| acacia_nav3d_tiled_bake_test_grid_tile(x, z, out))
}

/// Round-trip the test bake helper: it must return a non-empty buffer
/// that decodes back into the tiled navmesh.
#[test]
fn bake_test_grid_tile_loads_into_tiled_nav() {
    let (ptr, len) = bake(0, 0);
    assert!(!ptr.is_null());
    assert!(len > 0);

    let h = acacia_nav3d_tiled_create(10.0, 0);
    assert_ne!(h, 0);
    // SAFETY: the bake helper returned `len` readable bytes at `ptr`.
    let tile = unsafe { acacia_nav3d_tile_from_bytes(ptr, len, Out::null(), Out::null(), Out::null()) };
    assert_ne!(tile, 0, "tile decode failed");
    assert_eq!(acacia_nav3d_tiled_load_tile(h, tile, 0, 0, 0), FFI_TRUE);
    acacia_nav3d_tile_destroy(tile);

    acacia_nav3d_tiled_destroy(h);
    acacia_nav3d_tiled_free_test_bytes(ptr, len);
    acacia_nav3d_tiled_free_test_bytes(ptr, len);
}

#[test]
fn bake_test_grid_tile_refuses_out_of_range_coords() {
    assert_eq!(bake(-1, 0), (std::ptr::null_mut(), 0));
    assert_eq!(bake(0, 8), (std::ptr::null_mut(), 0));
    assert!(acacia_nav3d_tiled_bake_test_grid_tile(8, 0, Out::null()).is_null());
}

/// Two adjacent tiles produced by the bake helper must support a path
/// that crosses the tile boundary.
#[test]
fn bake_test_grid_tile_supports_cross_tile_path() {
    let (p0, len0) = bake(0, 0);
    let (p1, len1) = bake(1, 0);
    assert!(!p0.is_null() && !p1.is_null());

    let h = acacia_nav3d_tiled_create(10.0, 0);
    // SAFETY: the bake helper returned `len0` and `len1` readable bytes at
    // `p0` and `p1`.
    unsafe {
        let t0 = acacia_nav3d_tile_from_bytes(p0, len0, Out::null(), Out::null(), Out::null());
        let t1 = acacia_nav3d_tile_from_bytes(p1, len1, Out::null(), Out::null(), Out::null());
        assert_ne!(t0, 0);
        assert_ne!(t1, 0);
        assert_eq!(acacia_nav3d_tiled_load_tile(h, t0, 0, 0, 0), FFI_TRUE);
        assert_eq!(acacia_nav3d_tiled_load_tile(h, t1, 0, 0, 0), FFI_TRUE);
        acacia_nav3d_tile_destroy(t0);
        acacia_nav3d_tile_destroy(t1);
    }

    let q = acacia_nav3d_tiled_query_create(h);
    assert_ne!(q, 0);
    let mut waypoints = [FfiVec3 { x: 0.0, y: 0.0, z: 0.0 }; 64];
    let mut complete = 0_u8;
    let mut length = 0.0_f32;
    // SAFETY: `waypoints` holds `waypoints.len()` writable slots.
    let rc = unsafe {
        acacia_nav3d_tiled_query_find_path(
            q,
            FfiVec3 { x: 1.5, y: 0.0, z: 5.0 },
            FfiVec3 {
                x: 18.5,
                y: 0.0,
                z: 5.0,
            },
            waypoints.as_mut_ptr(),
            waypoints.len() as u32,
            Out::null(),
            Out::from(&mut complete),
            Out::from(&mut length),
        )
    };
    assert!(rc > 0, "cross-tile path failed: rc={}", rc);
    assert_eq!(complete, 1);
    assert!(length > 10.0);

    acacia_nav3d_tiled_query_destroy(q);
    acacia_nav3d_tiled_destroy(h);
    acacia_nav3d_tiled_free_test_bytes(p0, len0);
    acacia_nav3d_tiled_free_test_bytes(p1, len1);
}

#[test]
fn free_test_bytes_handles_null_and_zero_safely() {
    acacia_nav3d_tiled_free_test_bytes(std::ptr::null_mut(), 0);
    acacia_nav3d_tiled_free_test_bytes(std::ptr::null_mut(), 42);
}

#[test]
fn test_world_uninstall_refuses_handles_other_than_the_pinned_world() {
    let handle = acacia_test_world_install();
    assert_ne!(handle, 0);
    // A second install on the same thread is refused while one is pinned.
    assert_eq!(acacia_test_world_install(), 0);

    assert!(!acacia_test_world_uninstall(0));
    assert!(!acacia_test_world_uninstall(handle + 1));
    assert!(!acacia_test_world_uninstall(u64::MAX));
    // The refused calls left the pinned world in place.
    assert_eq!(
        read_world(|world| world.get_resource::<NavigationWorld3D>().is_some()),
        Some(true)
    );

    assert!(acacia_test_world_uninstall(handle));
    // The handle is stale once its world is freed.
    assert!(!acacia_test_world_uninstall(handle));
    assert_eq!(read_world(|_| ()), None);
}
