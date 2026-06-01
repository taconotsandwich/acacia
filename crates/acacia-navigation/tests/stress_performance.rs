//! Performance smoke tests. NOT regression suites -- they assert "no panic
//! and a generous timing budget" so a 10x slowdown is caught while
//! micro-variations don't trip CI. All tests are `#[ignore]` so they don't
//! slow the default `cargo test` run; opt in with `cargo test -- --ignored`.
//!
//! Budgets are sized for debug builds on a low-end developer machine, with
//! the expectation that release builds run dramatically faster.

use std::sync::Arc;
use std::time::Instant;

use acacia_core::Entity;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation::bake::{BakeObstacle, BakeSurface, NavMeshBakeSettings};
use acacia_navigation::navmesh::{NavMesh, NavMeshPolygon};
use acacia_navigation::obstacle::ObstacleShape;
use acacia_navigation::query::NavMeshQuery;
use acacia_navigation::{
    AgentType, NavBvh, NavMeshBuilder, NavigationWorld, RvoAgentParams, RvoSimulation,
};
use glam::{Quat, Vec2, Vec3};

// ---------------------------------------------------------------------------
// Helpers (intentionally duplicated from stress_pathological so the file is
// self-contained -- shared helpers across `tests/` integration files would
// require a `tests/common/` module the rest of the suite does not yet use)
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// Performance smoke tests (all #[ignore] -- run with `--ignored`)
// ---------------------------------------------------------------------------

#[test]
#[ignore = "perf smoke test; run with --ignored"]
fn rvo_100_agents_step_completes_under_500ms() {
    let mut sim = RvoSimulation::new();
    let params = RvoAgentParams::default();
    for i in 0..100 {
        let row = i / 10;
        let col = i % 10;
        let entity = Entity::new(i as u32, 1);
        sim.add_agent(entity, params);
        sim.set_position(entity, Vec2::new(col as f32, row as f32));
        // Aim toward center.
        let pos = Vec2::new(col as f32, row as f32);
        let dir = (Vec2::new(4.5, 4.5) - pos).normalize_or_zero();
        sim.set_preferred_velocity(entity, dir * params.max_speed);
    }
    let start = Instant::now();
    sim.step(0.016);
    let elapsed = start.elapsed();
    eprintln!("rvo_100_agents_step: {elapsed:?}");
    assert!(
        elapsed.as_millis() < 500,
        "100-agent step took {elapsed:?}; budget 500ms"
    );
}

#[test]
#[ignore = "perf smoke test; run with --ignored"]
fn rvo_1000_agents_step_completes_under_2s() {
    // 1000 agents in a 32x32 grid (1024 cells, last 24 cells unused).
    // With the previous brute-force neighbor sweep this was the bottleneck
    // -- O(n^2) = ~10^6 pairwise distance checks per tick. The 2D kd-tree
    // brings it down to O(n log n + n*k) where k is the per-agent neighbor
    // count. A 2-second budget is intentionally loose so debug builds on
    // slow machines still pass while a 10x regression would still fail.
    let mut sim = RvoSimulation::new();
    let params = RvoAgentParams::default();
    let center = Vec2::new(16.0, 16.0);
    for i in 0..1000 {
        let row = i / 32;
        let col = i % 32;
        let entity = Entity::new(i as u32, 1);
        sim.add_agent(entity, params);
        let pos = Vec2::new(col as f32, row as f32);
        sim.set_position(entity, pos);
        let dir = (center - pos).normalize_or_zero();
        sim.set_preferred_velocity(entity, dir * params.max_speed);
    }
    let start = Instant::now();
    sim.step(0.016);
    let elapsed = start.elapsed();
    eprintln!("rvo_1000_agents_step: {elapsed:?}");
    assert!(
        elapsed.as_secs_f32() < 2.0,
        "1000-agent step took {elapsed:?}; budget 2s"
    );
}

#[test]
#[ignore = "perf smoke test; run with --ignored"]
fn pathfind_on_1000_polygon_navmesh_completes_under_50ms() {
    // 32x32 grid -> 32 * 32 * 2 = 2048 polygons (slightly over 1000).
    let mesh = Arc::new(flat_grid_navmesh(32, 32));
    let query = NavMeshQuery::new(mesh);
    let start = Instant::now();
    let path = query.find_path(Vec3::new(0.5, 0.0, 0.5), Vec3::new(31.5, 0.0, 31.5));
    let elapsed = start.elapsed();
    eprintln!(
        "pathfind_on_1000_polygon_navmesh: {} polygons, {} waypoints, {elapsed:?}",
        2048,
        path.waypoints().len()
    );
    assert!(!path.waypoints().is_empty());
    assert!(
        elapsed.as_millis() < 50,
        "pathfind took {elapsed:?}; budget 50ms"
    );
}

#[test]
#[ignore = "perf smoke test; run with --ignored"]
fn bake_10000_triangle_surface_completes_under_5s() {
    // Subdivide a 10x10 m plane into ~10k triangles: 71x71 cell grid -> 5041
    // quads -> 10082 triangles. Use cell_size = 0.5 to limit voxel count.
    let cols = 72;
    let mut vertices: Vec<Vec3> = Vec::with_capacity(cols * cols);
    let step = 10.0 / 71.0;
    for r in 0..cols {
        for c in 0..cols {
            vertices.push(Vec3::new(c as f32 * step, 0.0, r as f32 * step));
        }
    }
    let mut indices: Vec<u32> = Vec::with_capacity(71 * 71 * 6);
    for r in 0..71 {
        for c in 0..71 {
            let bl = (r * cols + c) as u32;
            let br = bl + 1;
            let tl = bl + cols as u32;
            let tr = tl + 1;
            // Upward-facing winding in glam's right-handed coordinate system.
            indices.extend_from_slice(&[bl, tl, br, br, tl, tr]);
        }
    }
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(BakeSurface {
        vertices,
        indices,
        area_override: None,
    });
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings {
        cell_size: 0.5,
        cell_height: 0.2,
        ..NavMeshBakeSettings::default()
    };
    let start = Instant::now();
    let result = builder.bake(&agent, &settings);
    let elapsed = start.elapsed();
    eprintln!("bake_10000_triangles: {elapsed:?}");
    assert!(result.is_ok(), "bake failed: {:?}", result.err());
    assert!(elapsed.as_secs() < 5, "bake took {elapsed:?}; budget 5s");
}

#[test]
#[ignore = "perf smoke test; run with --ignored"]
fn recarve_with_100_obstacles_completes_under_2s() {
    let mut world = NavigationWorld::new();
    world.load_navmesh(0, flat_grid_navmesh(50, 50));

    // 100 random square footprints inside the mesh. Use a deterministic
    // pseudo-random walk so the test result is reproducible.
    let mut footprints: Vec<Vec<Vec2>> = Vec::with_capacity(100);
    let mut seed: u32 = 0x1234_5678;
    let mut next = || {
        seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (seed >> 16) as f32 / 65536.0
    };
    for _ in 0..100 {
        let cx = next() * 48.0 + 1.0;
        let cz = next() * 48.0 + 1.0;
        footprints.push(vec![
            Vec2::new(cx - 0.5, cz - 0.5),
            Vec2::new(cx + 0.5, cz - 0.5),
            Vec2::new(cx + 0.5, cz + 0.5),
            Vec2::new(cx - 0.5, cz + 0.5),
        ]);
    }

    let start = Instant::now();
    world.recarve(0, &footprints);
    let elapsed = start.elapsed();
    eprintln!("recarve_100_obstacles: {elapsed:?}");
    assert!(elapsed.as_secs() < 2, "recarve took {elapsed:?}; budget 2s");
}

#[test]
#[ignore = "perf smoke test; run with --ignored"]
fn full_bake_with_obstacle_completes_under_2s() {
    // Sanity: the full pipeline with a single obstacle should run quickly.
    let mut builder = NavMeshBuilder::new();
    builder.add_surface(BakeSurface {
        vertices: vec![
            Vec3::new(-10.0, 0.0, -10.0),
            Vec3::new(10.0, 0.0, -10.0),
            Vec3::new(10.0, 0.0, 10.0),
            Vec3::new(-10.0, 0.0, 10.0),
        ],
        // Upward-facing winding in glam's right-handed coordinate system.
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    });
    builder.add_obstacle(BakeObstacle {
        shape: ObstacleShape::Box {
            half_extents: Vec3::new(1.0, 1.0, 1.0),
        },
        transform: (Vec3::ZERO, Quat::IDENTITY),
    });
    let agent = AgentType::default();
    let settings = NavMeshBakeSettings::default();
    let start = Instant::now();
    let result = builder.bake(&agent, &settings);
    let elapsed = start.elapsed();
    eprintln!("full_bake_with_obstacle: {elapsed:?}");
    assert!(result.is_ok());
    assert!(elapsed.as_secs() < 2, "bake took {elapsed:?}; budget 2s");
}
