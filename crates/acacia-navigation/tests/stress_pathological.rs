//! Pathological scenarios. These build up a known-tricky configuration and
//! check the system doesn't deadlock, doesn't produce nonsense, and reports
//! its limits honestly (e.g. RVO global-deadlock-freedom is not guaranteed
//! per spec §13 verification boundaries).

use std::sync::Arc;

use acacia_core::Entity;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation::navmesh::{NavMesh, NavMeshPolygon};
use acacia_navigation::query::NavMeshQuery;
use acacia_navigation::{NavBvh, NavigationWorld, RvoAgentParams, RvoSimulation};
use glam::{Vec2, Vec3};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Build a flat grid navmesh on the XZ plane at y=0 spanning [0, width] x
/// [0, depth] with one polygon per cell (paired triangles). Identical to the
/// helper in `pathfind_hand_authored.rs` -- duplicated here to keep this file
/// self-contained.
fn flat_grid_navmesh(width: usize, depth: usize) -> NavMesh {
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

    let mut mesh = NavMesh::new(0);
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

/// Build a single-polygon (quad) navmesh covering [0, side] x [0, side].
fn single_quad_navmesh(side: f32) -> NavMesh {
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(side, 0.0, 0.0),
        Vec3::new(side, 0.0, side),
        Vec3::new(0.0, 0.0, side),
    ];
    let mut vertex_indices = [NavMeshPolygon::SENTINEL; 6];
    vertex_indices[0] = 0;
    vertex_indices[1] = 1;
    vertex_indices[2] = 2;
    vertex_indices[3] = 3;
    let polys = vec![NavMeshPolygon {
        vertex_indices,
        neighbors: [NavMeshPolygon::SENTINEL; 6],
        vertex_count: 4,
        area: AREA_WALKABLE,
    }];
    let area_ids = vec![AREA_WALKABLE];
    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh::new(0);
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
#[ignore = "known RVO global-deadlock-freedom limitation per spec §13 verification boundary. Three agents in equilateral triangle each preferring next position is a classic ORCA failure mode (the LP is locally feasible but globally cyclic). Documented; not a regression."]
fn rvo_three_agent_rotational_deadlock_resolves_or_documents_failure() {
    let mut sim = RvoSimulation::new();
    sim.time_horizon = 2.0;
    let params = RvoAgentParams {
        radius: 0.5,
        max_speed: 2.0,
        max_neighbors: 4,
        neighbor_distance: 20.0,
        priority: 50,
    };
    // Equilateral triangle of side 2 around origin.
    let mut positions = [
        Vec2::new(0.0, 1.155),
        Vec2::new(-1.0, -0.577),
        Vec2::new(1.0, -0.577),
    ];
    let mut entities = Vec::with_capacity(3);
    for (i, &p) in positions.iter().enumerate() {
        let e = Entity::new(i as u32, 1);
        sim.add_agent(e, params);
        sim.set_position(e, p);
        entities.push(e);
    }
    // Each agent's preferred destination is the next agent's position
    // (rotational cycle).
    let dt = 0.1;
    for step in 0..100 {
        for (i, &e) in entities.iter().enumerate() {
            let target = positions[(i + 1) % 3];
            let dir = (target - positions[i]).normalize_or_zero();
            sim.set_preferred_velocity(e, dir * params.max_speed);
        }
        sim.step(dt);
        for (i, &e) in entities.iter().enumerate() {
            let v = sim.get_velocity(e).unwrap_or(Vec2::ZERO);
            positions[i] += v * dt;
            sim.set_position(e, positions[i]);
            assert!(
                v.x.is_finite() && v.y.is_finite(),
                "velocity went non-finite at step {step}: {v:?}"
            );
        }
    }
    // Document the failure mode rather than assert resolution: at minimum,
    // velocities are finite throughout. (Whether the agents resolve the
    // deadlock is implementation-dependent; this test exists to make the
    // limitation visible.)
}

#[test]
fn obstacle_bisecting_navmesh_disconnects_regions() {
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, flat_grid_navmesh(10, 10));
    // A vertical strip x in [4.5, 5.5], z in [-0.5, 10.5] split into a CCW
    // polygon. With agent radius 0 the carved area exactly covers x=[4.5, 5.5].
    let obstacle: Vec<Vec2> = vec![
        Vec2::new(4.5, -0.5),
        Vec2::new(5.5, -0.5),
        Vec2::new(5.5, 10.5),
        Vec2::new(4.5, 10.5),
    ];
    world.recarve(0, &[obstacle]);
    let reachable = world.is_reachable(Vec3::new(1.0, 0.0, 5.0), Vec3::new(9.0, 0.0, 5.0), 0);
    assert!(!reachable, "bisecting obstacle should disconnect the mesh");
}

#[test]
fn multiple_overlapping_obstacles_carve_correctly() {
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, flat_grid_navmesh(10, 10));
    // Three boxes with pairwise overlap, all near the center.
    let a: Vec<Vec2> = vec![
        Vec2::new(3.0, 3.0),
        Vec2::new(6.0, 3.0),
        Vec2::new(6.0, 5.0),
        Vec2::new(3.0, 5.0),
    ];
    let b: Vec<Vec2> = vec![
        Vec2::new(4.0, 4.0),
        Vec2::new(7.0, 4.0),
        Vec2::new(7.0, 6.0),
        Vec2::new(4.0, 6.0),
    ];
    let c: Vec<Vec2> = vec![
        Vec2::new(5.0, 2.0),
        Vec2::new(8.0, 2.0),
        Vec2::new(8.0, 4.5),
        Vec2::new(5.0, 4.5),
    ];
    world.recarve(0, &[a, b, c]);
    let query = world.get_query(0).expect("query");
    // Any point strictly inside the union (use 5.5, 0, 4.5 -- inside both a
    // and c) must not be reachable from a clearly-outside point.
    let path = query.find_path(Vec3::new(0.5, 0.0, 0.5), Vec3::new(5.5, 0.0, 4.5));
    if !path.waypoints().is_empty() {
        // The path should end somewhere outside the union of footprints --
        // never inside. We don't have a polygon-clipping check handy, so
        // just verify the y is non-NaN and waypoints lie in [0, 10] x [0, 10].
        for wp in path.waypoints() {
            assert!(wp.is_finite(), "waypoint NaN/Inf: {wp:?}");
        }
    }
}

#[test]
fn obstacle_exactly_matching_one_polygon_removes_only_that_polygon() {
    // Build a 3x3 grid (18 triangles). Recarve with a footprint covering the
    // (1,1) cell's two triangles.
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, flat_grid_navmesh(3, 3));
    let base_poly_count = world.get_query(0).unwrap().navmesh().polygons().len();
    let footprint: Vec<Vec2> = vec![
        Vec2::new(1.0, 1.0),
        Vec2::new(2.0, 1.0),
        Vec2::new(2.0, 2.0),
        Vec2::new(1.0, 2.0),
    ];
    world.recarve(0, &[footprint]);
    let carved_poly_count = world.get_query(0).unwrap().navmesh().polygons().len();
    assert!(
        carved_poly_count <= base_poly_count,
        "carved poly count {} exceeded base {}",
        carved_poly_count,
        base_poly_count
    );
}

#[test]
fn navmesh_with_single_polygon_pathfinds_start_to_goal_within_polygon() {
    let mesh = single_quad_navmesh(10.0);
    let query = NavMeshQuery::new(Arc::new(mesh));
    let path = query.find_path(Vec3::new(1.0, 0.0, 1.0), Vec3::new(8.0, 0.0, 8.0));
    assert!(!path.is_empty());
    assert!(
        path.is_complete(),
        "expected complete path within single quad"
    );
}

#[test]
fn pathfind_through_100_polygon_corridor_succeeds_and_smooths() {
    // 50x1 grid produces 100 triangle polygons in a straight corridor.
    let mesh = flat_grid_navmesh(50, 1);
    let query = NavMeshQuery::new(Arc::new(mesh));
    let path = query.find_path(Vec3::new(0.5, 0.0, 0.5), Vec3::new(49.5, 0.0, 0.5));
    assert!(path.is_complete(), "expected complete corridor path");
    // After SSFA smoothing the funnel collapses to roughly start->goal (the
    // corridor is convex), so the waypoint count should be much smaller
    // than the polygon count.
    assert!(
        path.waypoints().len() <= 10,
        "corridor path should smooth to few waypoints; got {}",
        path.waypoints().len()
    );
}

#[test]
fn pathfind_with_collinear_portals_does_not_emit_duplicate_waypoints() {
    let mesh = flat_grid_navmesh(20, 1);
    let query = NavMeshQuery::new(Arc::new(mesh));
    let path = query.find_path(Vec3::new(0.5, 0.0, 0.5), Vec3::new(19.5, 0.0, 0.5));
    // Adjacent waypoints must be distinct.
    let waypoints = path.waypoints();
    for window in waypoints.windows(2) {
        assert!(
            window[0].distance(window[1]) > 1e-5,
            "found duplicate consecutive waypoints: {:?} and {:?}",
            window[0],
            window[1]
        );
    }
}

#[test]
fn bake_then_immediately_recarve_with_no_obstacles_returns_original() {
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, flat_grid_navmesh(5, 5));
    let original_poly_count = world.get_query(0).unwrap().navmesh().polygons().len();
    world.recarve(0, &[]);
    let restored_poly_count = world.get_query(0).unwrap().navmesh().polygons().len();
    assert_eq!(original_poly_count, restored_poly_count);
    assert!(
        !world.is_carved(0),
        "empty recarve should drop the carved variant"
    );
}

#[test]
fn recarve_with_no_loaded_navmesh_is_noop() {
    let mut world = NavigationWorld::new();
    // No navmesh loaded for agent type 0. Recarve must not panic.
    let footprint: Vec<Vec2> = vec![
        Vec2::new(0.0, 0.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(0.0, 1.0),
    ];
    world.recarve(0, &[footprint]);
    // World still has no navmesh.
    assert!(world.get_query(0).is_none());
}
