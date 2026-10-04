//! Handle lifetime, tile load/unload and cross-tile pathfinding.

use acacia_navigation_core::ffi::{
    acacia_tiled_nav_create, acacia_tiled_nav_destroy, acacia_tiled_nav_find_path,
    acacia_tiled_nav_load_tile_from_bytes, acacia_tiled_nav_unload_tile, ERROR_INVALID_HANDLE,
    FFI_FALSE, FFI_TRUE,
};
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
    use acacia_navigation_core::area::AREA_WALKABLE;
    use acacia_navigation_core::bvh::NavBvh;
    use acacia_navigation_core::navmesh::{NavMesh3D, NavMeshPolygon};
    use acacia_navigation_core::tiled::{write_tile, NavMeshTile3D, TileCoord};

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
    let mut mesh = NavMesh3D::new(0);
    mesh.set_for_test(vertices, polys, areas, bvh);
    let tile = NavMeshTile3D::from_navmesh(&mesh, TileCoord::new(0, 0), 10.0);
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
