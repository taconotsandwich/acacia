//! Async pathfinding integration: spin up a background thread via
//! `NavigationWorld3D::find_path_async` and assert it produces the same path as
//! the synchronous query.

use acacia_core::engine::ToScript;
use std::time::{Duration, Instant};

use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation3d::NavBvh;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use glam::Vec3;

fn flat_grid_nav_mesh(width: usize, depth: usize) -> NavMesh3D {
    let cols = width + 1;
    let rows = depth + 1;
    let mut vertices: Vec<Vec3> = Vec::with_capacity(cols * rows);
    for r in 0..rows {
        for c in 0..cols {
            vertices.push(Vec3::new(c as f32, 0.0, r as f32));
        }
    }
    let idx = |c: usize, r: usize| -> u32 { (r * cols + c) as u32 };
    let triangle_idx = |c: usize, r: usize, kind: usize| -> u32 { ((r * width + c) * 2 + kind) as u32 };

    let mut polys: Vec<NavMeshPolygon3D> = Vec::with_capacity(width * depth * 2);
    let mut area_ids: Vec<u8> = Vec::with_capacity(width * depth * 2);
    for r in 0..depth {
        for c in 0..width {
            let mut t_a_n = [NavMeshPolygon3D::SENTINEL; 6];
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

            let mut t_b_n = [NavMeshPolygon3D::SENTINEL; 6];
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

    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    let bvh = NavBvh::build(&polys, &vertices);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

fn make_triangle(verts: [u32; 3], neighbors: [u32; 3], area: u8) -> NavMeshPolygon3D {
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[0] = verts[0];
    vertex_indices[1] = verts[1];
    vertex_indices[2] = verts[2];
    let mut ns = [NavMeshPolygon3D::SENTINEL; 6];
    ns[0] = neighbors[0];
    ns[1] = neighbors[1];
    ns[2] = neighbors[2];
    NavMeshPolygon3D {
        vertex_indices,
        neighbors: ns,
        vertex_count: 3,
        area,
    }
}

#[test]
fn find_path_async_resolves_to_same_result_as_sync() {
    let mesh = flat_grid_nav_mesh(10, 10);
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), mesh);
    let start = Vec3::new(0.5, 0.0, 0.5);
    let goal = Vec3::new(8.5, 0.0, 8.5);

    let sync_path = world.find_path(start.to_script(), goal.to_script(), NavAgentTypeId::new(0));
    assert!(!sync_path.waypoints().is_empty(), "sync path is empty");

    let mut handle = world.find_path_async(start.to_script(), goal.to_script(), NavAgentTypeId::new(0));
    // Poll for up to 5 seconds.
    let deadline = Instant::now() + Duration::from_secs(5);
    let async_path = loop {
        if let Some(path) = handle.try_take() {
            break path;
        }
        if Instant::now() >= deadline {
            panic!("async path handle did not resolve within 5 seconds");
        }
        std::thread::sleep(Duration::from_millis(5));
    };

    assert_eq!(
        async_path.waypoints().len(),
        sync_path.waypoints().len(),
        "async/sync waypoint counts differ"
    );
    for (sync_wp, async_wp) in sync_path.waypoints().iter().zip(async_path.waypoints().iter()) {
        assert!(
            sync_wp.distance(*async_wp) < 1e-4,
            "async waypoint {async_wp:?} differs from sync waypoint {sync_wp:?}"
        );
    }
    assert_eq!(sync_path.is_complete(), async_path.is_complete());
}
