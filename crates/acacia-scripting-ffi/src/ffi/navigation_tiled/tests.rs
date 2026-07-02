use super::*;
use acacia_navigation::NavigationWorld;
use acacia_scripting_core::FfiVec3;

#[test]
fn create_returns_nonzero_handle() {
    let h = acacia_tiled_nav_create(10.0, 0);
    assert_ne!(h, 0);
    acacia_tiled_nav_destroy(h);
}

#[test]
fn create_rejects_bad_tile_size() {
    let h = acacia_tiled_nav_create(0.0, 0);
    assert_eq!(h, 0);
    let h = acacia_tiled_nav_create(-1.0, 0);
    assert_eq!(h, 0);
}

#[test]
fn destroy_invalid_handle_is_noop() {
    acacia_tiled_nav_destroy(0);
    acacia_tiled_nav_destroy(u64::MAX);
}

#[test]
fn unload_missing_tile_returns_false() {
    let h = acacia_tiled_nav_create(10.0, 0);
    let removed = acacia_tiled_nav_unload_tile(h, 7, 7);
    assert_eq!(removed, FFI_FALSE);
    acacia_tiled_nav_destroy(h);
}

#[test]
fn find_path_returns_error_for_invalid_handle() {
    unsafe {
        let zero = FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let rc = acacia_tiled_nav_find_path(
            0,
            zero,
            zero,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        );
        assert_eq!(rc, ERROR_INVALID_HANDLE);
    }
}

/// End-to-end smoke test: build a small grid mesh, split into one tile,
/// serialize, load via the FFI bytes path, then pathfind.
#[test]
fn load_then_find_path_via_ffi() {
    use acacia_navigation::area::AREA_WALKABLE;
    use acacia_navigation::bvh::NavBvh;
    use acacia_navigation::navmesh::{NavMesh, NavMeshPolygon};
    use acacia_navigation::tiled::{write_tile, NavMeshTile, TileCoord};

    // Build a single 10x10 grid mesh as one tile.
    let mut vertices: Vec<glam::Vec3> = Vec::new();
    for z in 0..=10 {
        for x in 0..=10 {
            vertices.push(glam::Vec3::new(x as f32, 0.0, z as f32));
        }
    }
    let vidx = |x: usize, z: usize| -> u32 { (z * 11 + x) as u32 };
    let mut polys: Vec<NavMeshPolygon> = Vec::new();
    let mut areas: Vec<u8> = Vec::new();
    let pidx = |x: usize, z: usize| -> u32 { (z * 10 + x) as u32 };
    for z in 0..10 {
        for x in 0..10 {
            let mut vi = [NavMeshPolygon::SENTINEL; 6];
            vi[0] = vidx(x, z);
            vi[1] = vidx(x + 1, z);
            vi[2] = vidx(x + 1, z + 1);
            vi[3] = vidx(x, z + 1);
            let mut ns = [NavMeshPolygon::SENTINEL; 6];
            ns[0] = if z > 0 {
                pidx(x, z - 1)
            } else {
                NavMeshPolygon::SENTINEL
            };
            ns[1] = if x < 9 {
                pidx(x + 1, z)
            } else {
                NavMeshPolygon::SENTINEL
            };
            ns[2] = if z < 9 {
                pidx(x, z + 1)
            } else {
                NavMeshPolygon::SENTINEL
            };
            ns[3] = if x > 0 {
                pidx(x - 1, z)
            } else {
                NavMeshPolygon::SENTINEL
            };
            polys.push(NavMeshPolygon {
                vertex_indices: vi,
                neighbors: ns,
                vertex_count: 4,
                area: AREA_WALKABLE,
            });
            areas.push(AREA_WALKABLE);
        }
    }
    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh::new(0);
    mesh.set_for_test(vertices, polys, areas, bvh);
    let tile = NavMeshTile::from_navmesh(&mesh, TileCoord::new(0, 0), 10.0);
    let bytes = write_tile(&tile);

    let h = acacia_tiled_nav_create(10.0, 0);
    assert_ne!(h, 0);
    let rc =
        unsafe { acacia_tiled_nav_load_tile_from_bytes(h, bytes.as_ptr(), bytes.len() as u32) };
    assert!(rc >= 0, "load failed: {}", rc);

    let mut waypoints = [FfiVec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }; 8];
    let mut count: u32 = 0;
    let mut complete: u8 = 0;
    let mut length: f32 = 0.0;
    let written = unsafe {
        acacia_tiled_nav_find_path(
            h,
            FfiVec3 {
                x: 1.5,
                y: 0.0,
                z: 1.5,
            },
            FfiVec3 {
                x: 8.5,
                y: 0.0,
                z: 8.5,
            },
            waypoints.as_mut_ptr(),
            waypoints.len() as u32,
            &mut count,
            &mut complete,
            &mut length,
        )
    };
    assert!(written > 0, "path was empty (rc={})", written);
    assert!(complete == 1);
    assert!(length > 0.0);

    let unloaded = acacia_tiled_nav_unload_tile(h, 0, 0);
    assert_eq!(unloaded, FFI_TRUE);
    acacia_tiled_nav_destroy(h);
}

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

#[test]
fn nav_world_register_rejects_zero_handle() {
    // Calling without a world pointer also fails, but we expect the
    // handle-zero check to short-circuit before the world lookup.
    assert_eq!(acacia_nav_world_register_tiled(0, 0), FFI_ERROR);
}

#[test]
fn nav_world_unregister_without_world_returns_false() {
    use acacia_scripting_core::ffi::world_ptr::clear_world_ptr;
    clear_world_ptr();
    assert_eq!(acacia_nav_world_unregister_tiled(42), FFI_ERROR);
}

/// End-to-end smoke: create a tiled mesh through the FFI, register it
/// with a NavigationWorld backed by the FFI world pointer, then verify
/// the registration round-trips and unregister removes it.
#[test]
fn nav_world_register_unregister_round_trip() {
    use acacia_ecs::world::World;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    let h = acacia_tiled_nav_create(10.0, 0);
    assert_ne!(h, 0);

    let mut world = World::new();
    world.insert_resource(NavigationWorld::new());
    set_world_ptr(&mut world as *mut World);

    assert_eq!(acacia_nav_world_register_tiled(0, h), FFI_TRUE);
    {
        let nav = world.get_resource::<NavigationWorld>().unwrap();
        assert!(
            nav.tiled_navmesh(0).is_some(),
            "register call must populate NavigationWorld::tiled_navmeshes"
        );
    }
    // Re-registration under the same id overwrites and still returns true.
    assert_eq!(acacia_nav_world_register_tiled(0, h), FFI_TRUE);
    // Unregistering returns true once.
    assert_eq!(acacia_nav_world_unregister_tiled(0), FFI_TRUE);
    // Second unregister is a no-op (no entry to remove).
    assert_eq!(acacia_nav_world_unregister_tiled(0), FFI_FALSE);

    clear_world_ptr();
    acacia_tiled_nav_destroy(h);
}

#[test]
fn nav_world_register_rejects_unknown_handle() {
    use acacia_ecs::world::World;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    let mut world = World::new();
    world.insert_resource(NavigationWorld::new());
    set_world_ptr(&mut world as *mut World);

    // Handle u64::MAX is almost certainly not in the registry.
    assert_eq!(acacia_nav_world_register_tiled(0, u64::MAX), FFI_ERROR);

    clear_world_ptr();
}

// -----------------------------------------------------------------
// Streaming FFI exports.
// -----------------------------------------------------------------

#[test]
fn set_streaming_policy_rejects_invalid_handle() {
    assert!(!acacia_tiled_nav_set_streaming_policy(
        0, 0.0, 0.0, 0.0, 5.0, 4
    ));
    assert!(!acacia_tiled_nav_set_streaming_policy(
        u64::MAX,
        0.0,
        0.0,
        0.0,
        5.0,
        4
    ));
}

#[test]
fn set_streaming_policy_rejects_non_finite_args() {
    let h = acacia_tiled_nav_create(10.0, 0);
    assert!(!acacia_tiled_nav_set_streaming_policy(
        h,
        f32::NAN,
        0.0,
        0.0,
        5.0,
        4
    ));
    assert!(!acacia_tiled_nav_set_streaming_policy(
        h, 0.0, 0.0, 0.0, -1.0, 4
    ));
    acacia_tiled_nav_destroy(h);
}

#[test]
fn set_streaming_policy_accepts_valid_args() {
    let h = acacia_tiled_nav_create(10.0, 0);
    assert!(acacia_tiled_nav_set_streaming_policy(
        h, 0.0, 0.0, 0.0, 5.0, 4
    ));
    acacia_tiled_nav_destroy(h);
}

#[test]
fn set_filesystem_source_round_trip() {
    use std::ffi::CString;

    let dir = std::env::temp_dir();
    let path = CString::new(dir.to_string_lossy().as_bytes()).unwrap();
    let h = acacia_tiled_nav_create(10.0, 0);
    unsafe {
        assert!(acacia_tiled_nav_set_filesystem_source(h, path.as_ptr()));
        // Invalid handle returns false.
        assert!(!acacia_tiled_nav_set_filesystem_source(0, path.as_ptr()));
        // Null path returns false.
        assert!(!acacia_tiled_nav_set_filesystem_source(h, std::ptr::null()));
    }
    acacia_tiled_nav_destroy(h);
}

#[test]
fn tick_streaming_reports_zeros_without_policy() {
    let h = acacia_tiled_nav_create(10.0, 0);
    unsafe {
        let mut loaded: u32 = 99;
        let mut unloaded: u32 = 99;
        let mut pending: u32 = 99;
        let mut failed: u32 = 99;
        let mut excess_in_range: u32 = 99;
        assert!(acacia_tiled_nav_tick_streaming(
            h,
            &mut loaded,
            &mut unloaded,
            &mut pending,
            &mut failed,
            &mut excess_in_range,
        ));
        assert_eq!(loaded, 0);
        assert_eq!(unloaded, 0);
        assert_eq!(pending, 0);
        assert_eq!(failed, 0);
        assert_eq!(excess_in_range, 0);
    }
    acacia_tiled_nav_destroy(h);
}

#[test]
fn tick_streaming_rejects_invalid_handle() {
    unsafe {
        assert!(!acacia_tiled_nav_tick_streaming(
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        ));
    }
}

/// End-to-end FFI smoke: write a real ATIL tile to a tempdir, point a
/// FilesystemTileSource at it, drive `tick_streaming` until the tile
/// loads.
#[test]
fn tick_streaming_loads_tile_via_filesystem_source() {
    use std::ffi::CString;

    // Reuse the test helper that mints an ATIL blob for tile (0, 0).
    let mut byte_len: u32 = 0;
    let ptr = unsafe { acacia_tiled_nav_bake_test_grid_tile(0, 0, &mut byte_len) };
    assert!(!ptr.is_null() && byte_len > 0);
    let bytes: Vec<u8> = unsafe { std::slice::from_raw_parts(ptr, byte_len as usize).to_vec() };
    unsafe { acacia_tiled_nav_free_test_bytes(ptr, byte_len) };

    let dir = tempfile::tempdir().expect("tempdir");
    let tile_path = dir.path().join("tile_0_0.atil");
    std::fs::write(&tile_path, &bytes).expect("write tile bytes");

    let dir_cstr = CString::new(dir.path().to_string_lossy().as_bytes()).unwrap();
    let h = acacia_tiled_nav_create(10.0, 0);
    assert_ne!(h, 0);
    unsafe {
        assert!(acacia_tiled_nav_set_filesystem_source(h, dir_cstr.as_ptr()));
    }
    // Anchor inside tile (0, 0).
    assert!(acacia_tiled_nav_set_streaming_policy(
        h, 5.0, 0.0, 5.0, 2.0, 16
    ));

    // Tick until at least one tile loads, with a modest timeout.
    let mut total_loaded = 0_u32;
    for _ in 0..50 {
        let mut loaded: u32 = 0;
        let mut unloaded: u32 = 0;
        let mut pending: u32 = 0;
        let mut failed: u32 = 0;
        let mut excess_in_range: u32 = 0;
        unsafe {
            assert!(acacia_tiled_nav_tick_streaming(
                h,
                &mut loaded,
                &mut unloaded,
                &mut pending,
                &mut failed,
                &mut excess_in_range,
            ));
        }
        total_loaded += loaded;
        if pending == 0 && total_loaded > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(
        total_loaded >= 1,
        "expected the central tile to load, got total_loaded={}",
        total_loaded
    );
    acacia_tiled_nav_destroy(h);
}
