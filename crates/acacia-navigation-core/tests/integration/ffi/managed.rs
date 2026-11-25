use std::time::{Duration, Instant};

use acacia_ecs::world::World;
use acacia_navigation_core::area::AREA_WALKABLE;
use acacia_navigation_core::ffi::managed::FfiNavMeshHit;
use acacia_navigation_core::ffi::managed::bake::{
    FfiNavMeshBakeSettings, acacia_nav_bake_tiled_count, acacia_nav_bake_tiled_destroy,
};
use acacia_navigation_core::ffi::managed::path::{
    acacia_nav_find_path, acacia_nav_find_path_async, acacia_nav_get_area_cost,
    acacia_nav_is_reachable, acacia_nav_path_handle_destroy, acacia_nav_path_handle_is_complete,
    acacia_nav_path_handle_try_take, acacia_nav_sample_position, acacia_nav_set_area_cost,
};
use acacia_navigation_core::ffi::{
    ERROR_INVALID_HANDLE, ERROR_NO_WORLD, FFI_ERROR, FFI_TRUE, TRUNCATED,
};
use acacia_navigation_core::navmesh::{NavMesh3D, NavMeshPolygon};
use acacia_navigation_core::{NavBvh, NavigationWorld};
use acacia_scripting_core::abi::{Out, out_value};
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiVec3, StatusCode};
use glam::Vec3;

mod buffers;

fn flat_grid_navmesh(width: usize, depth: usize) -> NavMesh3D {
    let cols = width + 1;
    let rows = depth + 1;
    let mut vertices: Vec<Vec3> = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            vertices.push(Vec3::new(c as f32, 0.0, r as f32));
        }
    }
    let idx = |c: usize, r: usize| -> u32 { (r * cols + c) as u32 };
    let triangle_idx =
        |c: usize, r: usize, kind: usize| -> u32 { ((r * width + c) * 2 + kind) as u32 };

    let mut polys: Vec<NavMeshPolygon> = Vec::with_capacity(width * depth * 2);
    let mut area_ids: Vec<u8> = Vec::with_capacity(width * depth * 2);
    for r in 0..depth {
        for c in 0..width {
            let mut t_a_n = [NavMeshPolygon::SENTINEL; 6];
            if r > 0 {
                t_a_n[0] = triangle_idx(c, r - 1, 1);
            }
            t_a_n[1] = triangle_idx(c, r, 1);
            if c > 0 {
                t_a_n[2] = triangle_idx(c - 1, r, 1);
            }
            polys.push(make_triangle(
                [idx(c, r), idx(c + 1, r), idx(c, r + 1)],
                [t_a_n[0], t_a_n[1], t_a_n[2]],
                AREA_WALKABLE,
            ));
            area_ids.push(AREA_WALKABLE);

            let mut t_b_n = [NavMeshPolygon::SENTINEL; 6];
            if c + 1 < width {
                t_b_n[0] = triangle_idx(c + 1, r, 0);
            }
            if r + 1 < depth {
                t_b_n[1] = triangle_idx(c, r + 1, 0);
            }
            t_b_n[2] = triangle_idx(c, r, 0);
            polys.push(make_triangle(
                [idx(c + 1, r), idx(c + 1, r + 1), idx(c, r + 1)],
                [t_b_n[0], t_b_n[1], t_b_n[2]],
                AREA_WALKABLE,
            ));
            area_ids.push(AREA_WALKABLE);
        }
    }

    let mut mesh = NavMesh3D::new(0);
    let bvh = NavBvh::build(&polys, &vertices);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

fn make_triangle(verts: [u32; 3], neighbors: [u32; 3], area: u8) -> NavMeshPolygon {
    let mut vertex_indices = [NavMeshPolygon::SENTINEL; 6];
    vertex_indices[0] = verts[0];
    vertex_indices[1] = verts[1];
    vertex_indices[2] = verts[2];
    let mut ns = [NavMeshPolygon::SENTINEL; 6];
    ns[0] = neighbors[0];
    ns[1] = neighbors[1];
    ns[2] = neighbors[2];
    NavMeshPolygon {
        vertex_indices,
        neighbors: ns,
        vertex_count: 3,
        area,
    }
}

fn setup_world_with_navmesh() -> World {
    let mut world = World::new();
    let mut nav = NavigationWorld::new();
    nav.load_navmesh(0, flat_grid_navmesh(10, 10));
    world.insert_resource(nav);
    world
}

fn ffi_vec3(x: f32, y: f32, z: f32) -> FfiVec3 {
    FfiVec3 { x, y, z }
}

#[test]
fn ffi_find_path_writes_waypoints() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let mut waypoints = [FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }; 32];
        let mut count = 0_u32;
        let mut is_complete = 0_u8;
        let mut total_length = 0.0_f32;
        // SAFETY: `waypoints` holds `waypoints.len()` writable slots.
        let written = unsafe {
            acacia_nav_find_path(
                ffi_vec3(0.5, 0.0, 0.5),
                ffi_vec3(8.5, 0.0, 8.5),
                0,
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                Out::from(&mut count),
                Out::from(&mut is_complete),
                Out::from(&mut total_length),
            )
        };
        assert!(
            written >= 2,
            "expected at least two waypoints, got {}",
            written
        );
        assert_eq!(count, written as u32);
        assert_ne!(is_complete, 0);
        assert!(total_length > 0.0);
        for wp in &waypoints[..written as usize] {
            assert!(wp.y.abs() < 1e-4, "waypoint off plane: {wp:?}");
        }
    })
    .expect("no world is bound");
}

#[test]
fn ffi_find_path_with_small_buffer_returns_truncation_code() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let mut waypoints = [FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }; 1];
        let mut count = 0_u32;
        // SAFETY: `waypoints` holds `waypoints.len()` writable slots.
        let written = unsafe {
            acacia_nav_find_path(
                ffi_vec3(0.5, 0.0, 0.5),
                ffi_vec3(8.5, 0.0, 8.5),
                0,
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                Out::from(&mut count),
                Out::null(),
                Out::null(),
            )
        };
        assert_eq!(written, TRUNCATED);
        assert!(
            count >= 2,
            "expected total waypoint count >= 2, got {}",
            count
        );
    })
    .expect("no world is bound");
}

#[test]
fn ffi_find_path_no_world_returns_error() {
    // SAFETY: a null buffer with capacity 0 is an empty buffer.
    let (written, _) = out_value(|out| unsafe {
        acacia_nav_find_path(
            ffi_vec3(0.0, 0.0, 0.0),
            ffi_vec3(1.0, 0.0, 1.0),
            0,
            std::ptr::null_mut(),
            0,
            out,
            Out::null(),
            Out::null(),
        )
    });
    assert_eq!(written, ERROR_NO_WORLD);
}

#[test]
fn ffi_find_path_async_handle_resolves() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let handle =
            acacia_nav_find_path_async(ffi_vec3(0.5, 0.0, 0.5), ffi_vec3(8.5, 0.0, 8.5), 0);
        assert_ne!(handle, 0);

        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            if acacia_nav_path_handle_is_complete(handle) {
                break;
            }
            if Instant::now() >= deadline {
                acacia_nav_path_handle_destroy(handle);
                panic!("async handle did not resolve in 5s");
            }
            std::thread::sleep(Duration::from_millis(5));
        }

        let mut waypoints = [FfiVec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        }; 32];
        let mut count = 0_u32;
        let mut is_complete = 0_u8;
        let mut total_length = 0.0_f32;
        // SAFETY: `waypoints` holds `waypoints.len()` writable slots.
        let written = unsafe {
            acacia_nav_path_handle_try_take(
                handle,
                waypoints.as_mut_ptr(),
                waypoints.len() as u32,
                Out::from(&mut count),
                Out::from(&mut is_complete),
                Out::from(&mut total_length),
            )
        };
        assert!(
            written >= 2,
            "expected at least two waypoints from async, got {}",
            written
        );
        assert_eq!(count, written as u32);
        assert_ne!(is_complete, 0);
        assert!(total_length > 0.0);

        // Subsequent try_take on a completed handle is idempotent: it returns
        // the same data with TRUNCATED for a zero-capacity probe.
        // SAFETY: a null buffer with capacity 0 is an empty buffer.
        let (probe, probe_count) = out_value(|out| unsafe {
            acacia_nav_path_handle_try_take(
                handle,
                std::ptr::null_mut(),
                0,
                out,
                Out::null(),
                Out::null(),
            )
        });
        // probe.= TRUNCATED if count > capacity (which it is: count > 0, cap=0)
        assert_eq!(probe, TRUNCATED);
        assert_eq!(probe_count as i32, written);

        acacia_nav_path_handle_destroy(handle);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_path_handle_invalid_id_returns_error() {
    assert!(!acacia_nav_path_handle_is_complete(0));
    // SAFETY: a null buffer with capacity 0 is an empty buffer.
    let r = unsafe {
        acacia_nav_path_handle_try_take(
            0,
            std::ptr::null_mut(),
            0,
            Out::null(),
            Out::null(),
            Out::null(),
        )
    };
    assert_eq!(r, ERROR_INVALID_HANDLE);
    // Destroy on unknown id is a no-op.
    acacia_nav_path_handle_destroy(99_999_999);
}

#[test]
fn ffi_sample_position_returns_hit() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let mut hit = FfiNavMeshHit {
            position: ffi_vec3(f32::NAN, f32::NAN, f32::NAN),
            normal: ffi_vec3(0.0, 0.0, 0.0),
            distance: 0.0,
            polygon_index: 0,
            area: 0,
        };
        let ok = acacia_nav_sample_position(ffi_vec3(2.0, 0.5, 2.0), 2.0, 0, Out::from(&mut hit));
        assert_eq!(ok, FFI_TRUE);
        assert!(hit.position.y.abs() < 1e-3);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_sample_position_null_returns_false() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let ok = acacia_nav_sample_position(ffi_vec3(0.0, 0.0, 0.0), 2.0, 0, Out::null());
        assert_eq!(ok, FFI_ERROR);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_set_get_area_cost_roundtrips() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let status = acacia_nav_set_area_cost(0, 3, 0.5);
        assert_eq!(status, StatusCode::Ok);
        let cost = acacia_nav_get_area_cost(0, 3);
        assert!((cost - 0.5).abs() < 1e-5, "got cost {cost}");
    })
    .expect("no world is bound");
}

#[test]
fn ffi_is_reachable_within_navmesh_returns_true() {
    let mut world = setup_world_with_navmesh();
    enter_world(&mut world, |_| {
        let reachable =
            acacia_nav_is_reachable(ffi_vec3(0.5, 0.0, 0.5), ffi_vec3(8.5, 0.0, 8.5), 0);
        assert_eq!(reachable, FFI_TRUE);
    })
    .expect("no world is bound");
}

#[test]
fn ffi_layout_size_align() {
    // FfiNavMeshHit = 2*Vec3(12) + f32(4) + u32(4) + u32(4) = 36, align 4
    assert_eq!(std::mem::size_of::<FfiNavMeshHit>(), 36);
    assert_eq!(std::mem::align_of::<FfiNavMeshHit>(), 4);
}

#[test]
fn ffi_bake_settings_layout() {
    // Must match the bindgen-generated struct on the C# side, 40 bytes
    // total with explicit padding bytes so the layout is identical
    // across alignment boundaries.
    assert_eq!(std::mem::size_of::<FfiNavMeshBakeSettings>(), 40);
    assert_eq!(std::mem::align_of::<FfiNavMeshBakeSettings>(), 4);
}

#[test]
fn ffi_bake_tiled_count_invalid_handle_returns_minus_one() {
    assert_eq!(acacia_nav_bake_tiled_count(0), -1);
    assert_eq!(acacia_nav_bake_tiled_count(u64::MAX), -1);
}

#[test]
fn ffi_bake_tiled_destroy_invalid_handle_is_safe() {
    assert!(!acacia_nav_bake_tiled_destroy(0));
    assert!(!acacia_nav_bake_tiled_destroy(u64::MAX));
}
