//! The bake/free helpers and the transient world the managed test suite uses
//! as fixtures.

use std::mem::MaybeUninit;

use acacia_navigation_core::NavigationWorld;
use acacia_navigation_core::ffi::{
    acacia_test_world_install, acacia_test_world_uninstall, acacia_tiled_nav_bake_test_grid_tile,
    acacia_tiled_nav_create, acacia_tiled_nav_destroy, acacia_tiled_nav_find_path,
    acacia_tiled_nav_free_test_bytes, acacia_tiled_nav_load_tile_from_bytes,
};
use acacia_scripting_core::FfiVec3;
use acacia_scripting_core::ffi::access::read_world;

/// Bakes the test grid tile at `(x, z)` and returns its pointer and length.
fn bake(x: i32, z: i32) -> (*mut u8, u32) {
    let mut len = MaybeUninit::uninit();
    let ptr = acacia_tiled_nav_bake_test_grid_tile(x, z, Some(&mut len));
    // SAFETY: the bake helper writes `out_len` on every path.
    (ptr, unsafe { len.assume_init() })
}

/// Round-trip the test bake helper: it must return a non-empty buffer
/// that decodes back into the tiled navmesh.
#[test]
fn bake_test_grid_tile_loads_into_tiled_nav() {
    let (ptr, len) = bake(0, 0);
    assert!(!ptr.is_null());
    assert!(len > 0);

    let h = acacia_tiled_nav_create(10.0, 0);
    assert_ne!(h, 0);
    // SAFETY: the bake helper returned `len` readable bytes at `ptr`.
    let rc = unsafe { acacia_tiled_nav_load_tile_from_bytes(h, ptr, len) };
    assert!(rc >= 0, "load failed: {}", rc);

    acacia_tiled_nav_destroy(h);
    // SAFETY: `ptr` and `len` came from the bake helper and are freed once.
    unsafe { acacia_tiled_nav_free_test_bytes(ptr, len) };
}

#[test]
fn bake_test_grid_tile_refuses_out_of_range_coords() {
    assert_eq!(bake(-1, 0), (std::ptr::null_mut(), 0));
    assert_eq!(bake(0, 8), (std::ptr::null_mut(), 0));
    assert!(acacia_tiled_nav_bake_test_grid_tile(8, 0, None).is_null());
}

/// Two adjacent tiles produced by the bake helper must support a path
/// that crosses the tile boundary.
#[test]
fn bake_test_grid_tile_supports_cross_tile_path() {
    let (p0, len0) = bake(0, 0);
    let (p1, len1) = bake(1, 0);
    assert!(!p0.is_null() && !p1.is_null());

    let h = acacia_tiled_nav_create(10.0, 0);
    // SAFETY: the bake helper returned `len0` and `len1` readable bytes at
    // `p0` and `p1`.
    unsafe {
        assert!(acacia_tiled_nav_load_tile_from_bytes(h, p0, len0) >= 0);
        assert!(acacia_tiled_nav_load_tile_from_bytes(h, p1, len1) >= 0);
    }

    let mut waypoints = [FfiVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }; 64];
    let mut complete = MaybeUninit::uninit();
    let mut length = MaybeUninit::uninit();
    // SAFETY: `waypoints` holds `waypoints.len()` writable slots.
    let rc = unsafe {
        acacia_tiled_nav_find_path(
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
            None,
            Some(&mut complete),
            Some(&mut length),
        )
    };
    assert!(rc > 0, "cross-tile path failed: rc={}", rc);
    // SAFETY: a found path writes every out parameter it was given.
    let (complete, length): (u8, f32) = unsafe { (complete.assume_init(), length.assume_init()) };
    assert_eq!(complete, 1);
    assert!(length > 10.0);

    acacia_tiled_nav_destroy(h);
    // SAFETY: each pointer and length came from the bake helper and is freed
    // once.
    unsafe {
        acacia_tiled_nav_free_test_bytes(p0, len0);
        acacia_tiled_nav_free_test_bytes(p1, len1);
    }
}

#[test]
fn free_test_bytes_handles_null_and_zero_safely() {
    // SAFETY: a null pointer is ignored whatever the length.
    unsafe {
        acacia_tiled_nav_free_test_bytes(std::ptr::null_mut(), 0);
        acacia_tiled_nav_free_test_bytes(std::ptr::null_mut(), 42);
    }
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
        read_world(|world| world.get_resource::<NavigationWorld>().is_some()),
        Some(true)
    );

    assert!(acacia_test_world_uninstall(handle));
    // The handle is stale once its world is freed.
    assert!(!acacia_test_world_uninstall(handle));
    assert_eq!(read_world(|_| ()), None);
}
