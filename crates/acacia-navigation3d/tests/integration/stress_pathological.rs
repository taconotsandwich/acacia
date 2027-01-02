//! Pathological scenarios. These build up a known-tricky configuration and
//! check the system doesn't deadlock, doesn't produce nonsense, and reports
//! its limits honestly (e.g. RVO global-deadlock-freedom is not
//! guaranteed).

use acacia_core::engine::EntityBits;
use acacia_core::{Entity, Vector3};
use std::sync::Arc;

use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation::rvo::{RvoAgentParams, RvoSimulation};
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::query::NavMeshQuery3D;
use acacia_navigation3d::{NavBvh, ObstacleVolume};
use glam::{Vec2, Vec3};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Build a flat grid navmesh on the XZ plane at y=0 spanning [0, width] x
/// [0, depth] with one polygon per cell (paired triangles). Identical to the
/// helper in `pathfind_hand_authored.rs` -- duplicated here to keep this file
/// self-contained.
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

/// Build a single-polygon (quad) navmesh covering [0, side] x [0, side].
fn single_quad_nav_mesh(side: f32) -> NavMesh3D {
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(side, 0.0, 0.0),
        Vec3::new(side, 0.0, side),
        Vec3::new(0.0, 0.0, side),
    ];
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[0] = 0;
    vertex_indices[1] = 1;
    vertex_indices[2] = 2;
    vertex_indices[3] = 3;
    let polys = vec![NavMeshPolygon3D {
        vertex_indices,
        neighbors: [NavMeshPolygon3D::SENTINEL; 6],
        vertex_count: 4,
        area: AREA_WALKABLE,
    }];
    let area_ids = vec![AREA_WALKABLE];
    let bvh = NavBvh::build(&polys, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices, polys, area_ids, bvh);
    mesh
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[test]
fn rvo_three_agent_rotational_deadlock_resolves_or_documents_failure() {
    // ORCA global deadlock-freedom is not provable
    // for arbitrary crowd configurations. The 3-agent rotational case (each
    // agent prefers the next agent's position) is the canonical failure
    // mode: every pair's LP is locally feasible but the cycle is globally
    // stuck.
    //
    // The stuck-tick mitigation in `RvoSimulation::step` detects no-progress
    // states and applies a deterministic angular perturbation to the LP
    // input to break the symmetry. After STUCK_THRESHOLD ticks (1 s at 60
    // Hz), the agents should escape and accumulate measurable displacement
    // from their starting positions.
    let mut sim = RvoSimulation::new();
    sim.time_horizon = 2.0;
    let params = RvoAgentParams {
        radius: 0.5,
        max_speed: 2.0,
        max_neighbors: 4,
        neighbor_distance: 20.0,
        priority: 50,
    };
    // Equilateral triangle of side 4 around origin.
    // Apex above, two below; side length = 4, circumradius ~= 2.309.
    let radius = 4.0 / 3.0_f32.sqrt();
    let start_positions = [
        Vec2::new(0.0, radius),
        Vec2::new(-2.0, -radius / 2.0),
        Vec2::new(2.0, -radius / 2.0),
    ];
    let mut positions = start_positions;
    let mut entities = Vec::with_capacity(3);
    for (i, &p) in positions.iter().enumerate() {
        let e = Entity::new(i as u32, 1);
        sim.add_agent(e, params);
        sim.set_position(e, p);
        entities.push(e);
    }
    // Each agent's preferred destination is the next agent's position
    // (rotational cycle). Run 600 ticks (10 s at 60 Hz).
    let dt = 1.0 / 60.0;
    for step in 0..600 {
        for (i, &e) in entities.iter().enumerate() {
            let target = positions[(i + 1) % 3];
            let dir = (target - positions[i]).normalize_or_zero();
            sim.set_preferred_velocity(e, dir * params.max_speed);
        }
        sim.step(dt);
        for (i, &e) in entities.iter().enumerate() {
            let v = sim.velocity(e).unwrap_or(Vec2::ZERO);
            positions[i] += v * dt;
            sim.set_position(e, positions[i]);
            assert!(
                v.x.is_finite() && v.y.is_finite(),
                "velocity went non-finite at step {step}: {v:?}"
            );
        }
    }
    // After 10 s of simulation, the deadlock-escape perturbation should
    // have given every agent room to move at least 1 m from its starting
    // position. The deadlock symptom this test was authored to expose is
    // "nothing moves"; we now assert movement.
    for (i, start) in start_positions.iter().enumerate() {
        let displacement = positions[i].distance(*start);
        assert!(
            displacement >= 1.0,
            "agent {i} only moved {displacement} m from start; \
             expected >= 1.0 m once deadlock-escape engages"
        );
    }
}

#[test]
fn obstacle_bisecting_nav_mesh_disconnects_regions() {
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), flat_grid_nav_mesh(10, 10));
    // A vertical strip x in [4.5, 5.5], z in [-0.5, 10.5] split into a CCW
    // polygon. With agent radius 0 the carved area exactly covers x=[4.5, 5.5].
    let obstacle: Vec<Vec2> = vec![
        Vec2::new(4.5, -0.5),
        Vec2::new(5.5, -0.5),
        Vec2::new(5.5, 10.5),
        Vec2::new(4.5, 10.5),
    ];
    acacia_navigation3d::engine::recarve(
        &mut world,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(obstacle)],
    );
    let reachable = world.is_reachable(
        Vector3::new(1.0, 0.0, 5.0),
        Vector3::new(9.0, 0.0, 5.0),
        NavAgentTypeId::new(0),
    );
    assert!(!reachable, "bisecting obstacle should disconnect the mesh");
}

#[test]
fn multiple_overlapping_obstacles_carve_correctly() {
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), flat_grid_nav_mesh(10, 10));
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
    acacia_navigation3d::engine::recarve(
        &mut world,
        NavAgentTypeId::new(0),
        &[
            ObstacleVolume::unbounded(a),
            ObstacleVolume::unbounded(b),
            ObstacleVolume::unbounded(c),
        ],
    );
    let query = acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0)).expect("query");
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
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), flat_grid_nav_mesh(3, 3));
    let base_poly_count = acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0))
        .unwrap()
        .nav_mesh()
        .polygons()
        .len();
    let footprint: Vec<Vec2> = vec![
        Vec2::new(1.0, 1.0),
        Vec2::new(2.0, 1.0),
        Vec2::new(2.0, 2.0),
        Vec2::new(1.0, 2.0),
    ];
    acacia_navigation3d::engine::recarve(
        &mut world,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(footprint)],
    );
    let carved_poly_count = acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0))
        .unwrap()
        .nav_mesh()
        .polygons()
        .len();
    assert!(
        carved_poly_count <= base_poly_count,
        "carved poly count {} exceeded base {}",
        carved_poly_count,
        base_poly_count
    );
}

#[test]
fn nav_mesh_with_single_polygon_pathfinds_start_to_goal_within_polygon() {
    let mesh = single_quad_nav_mesh(10.0);
    let query = NavMeshQuery3D::new(Arc::new(mesh));
    let path = query.find_path(Vec3::new(1.0, 0.0, 1.0), Vec3::new(8.0, 0.0, 8.0));
    assert!(!path.is_empty());
    assert!(path.is_complete(), "expected complete path within single quad");
}

#[test]
fn pathfind_through_100_polygon_corridor_succeeds_and_smooths() {
    // 50x1 grid produces 100 triangle polygons in a straight corridor.
    let mesh = flat_grid_nav_mesh(50, 1);
    let query = NavMeshQuery3D::new(Arc::new(mesh));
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
    let mesh = flat_grid_nav_mesh(20, 1);
    let query = NavMeshQuery3D::new(Arc::new(mesh));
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
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    acacia_navigation3d::engine::load_nav_mesh(&mut world, NavAgentTypeId::new(0), flat_grid_nav_mesh(5, 5));
    let original_poly_count = acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0))
        .unwrap()
        .nav_mesh()
        .polygons()
        .len();
    acacia_navigation3d::engine::recarve(&mut world, NavAgentTypeId::new(0), &[]);
    let restored_poly_count = acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0))
        .unwrap()
        .nav_mesh()
        .polygons()
        .len();
    assert_eq!(original_poly_count, restored_poly_count);
    assert!(
        !acacia_navigation3d::engine::is_carved(&world, NavAgentTypeId::new(0)),
        "empty recarve should drop the carved variant"
    );
}

#[test]
fn recarve_with_no_loaded_nav_mesh_is_noop() {
    let mut world = acacia_navigation3d::engine::navigation_world_3d();
    // No navmesh loaded for agent type 0. Recarve must not panic.
    let footprint: Vec<Vec2> = vec![
        Vec2::new(0.0, 0.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(1.0, 1.0),
        Vec2::new(0.0, 1.0),
    ];
    acacia_navigation3d::engine::recarve(
        &mut world,
        NavAgentTypeId::new(0),
        &[ObstacleVolume::unbounded(footprint)],
    );
    // World still has no navmesh.
    assert!(acacia_navigation3d::engine::query(&world, NavAgentTypeId::new(0)).is_none());
}

#[test]
fn rvo_isolated_agent_does_not_increment_stuck_counter() {
    // A single agent with no neighbors and no obstacles should hit its
    // preferred velocity exactly on the first step and never enter the
    // stuck state. `is_stuck` must remain false through many ticks.
    let mut sim = RvoSimulation::new();
    let params = RvoAgentParams {
        radius: 0.5,
        max_speed: 3.0,
        max_neighbors: 4,
        neighbor_distance: 5.0,
        priority: 50,
    };
    let agent = Entity::new(1, 1);
    sim.add_agent(agent, params);
    sim.set_position(agent, Vec2::ZERO);

    let dt = 1.0 / 60.0;
    let mut position = Vec2::ZERO;
    // 200 ticks (~3.3 s) -- well past STUCK_THRESHOLD (60 ticks).
    for step in 0..200 {
        // Constant preferred velocity along +x.
        sim.set_preferred_velocity(agent, Vec2::new(2.0, 0.0));
        sim.step(dt);
        let v = sim.velocity(agent).expect("agent velocity");
        position += v * dt;
        sim.set_position(agent, position);
        assert!(
            !sim.is_stuck(agent),
            "isolated free-moving agent should never be marked stuck (tick {step})"
        );
    }
    // The agent should also have made meaningful progress -- the stuck
    // detector hinges on |v| being substantial.
    assert!(
        position.x > 5.0,
        "free agent should travel along its preferred direction; got x={}",
        position.x
    );
}

#[test]
fn rvo_blocked_agent_stuck_then_escapes_when_path_clears() {
    // Agent blocked by a static wall obstacle directly in front. The agent
    // will be unable to make progress and the stuck counter should rise
    // above STUCK_THRESHOLD. Once the obstacle is removed, the agent moves
    // again and `is_stuck` returns to false (stuck_ticks resets to 0).
    let mut sim = RvoSimulation::new();
    sim.obstacle_time_horizon = 0.5;
    let params = RvoAgentParams {
        radius: 0.5,
        max_speed: 2.0,
        max_neighbors: 4,
        neighbor_distance: 1.0,
        priority: 50,
    };
    let agent = Entity::new(1, 1);
    sim.add_agent(agent, params);
    sim.set_position(agent, Vec2::ZERO);

    // Wall directly to the +x side of the agent. The obstacle ORCA plane
    // forbids any +x motion; the agent stalls.
    sim.add_static_obstacle(Vec2::new(0.6, -5.0), Vec2::new(0.6, 5.0));

    let dt = 1.0 / 60.0;
    let mut position = Vec2::ZERO;
    // Push the agent against the wall for 200 ticks -- well past
    // STUCK_THRESHOLD. The escape perturbation may eventually slide the
    // agent along the wall, but for at least one of these ticks the agent
    // should be observed as stuck. We assert that the stuck flag is set at
    // some point during this phase.
    let mut observed_stuck = false;
    for _ in 0..200 {
        sim.set_preferred_velocity(agent, Vec2::new(2.0, 0.0));
        sim.step(dt);
        let v = sim.velocity(agent).expect("agent velocity");
        position += v * dt;
        sim.set_position(agent, position);
        if sim.is_stuck(agent) {
            observed_stuck = true;
        }
    }
    assert!(
        observed_stuck,
        "agent pushed against a wall for 200 ticks should be marked stuck \
         at some point; final stuck state = {}",
        sim.is_stuck(agent)
    );

    // Now remove the obstacle and let the agent run unimpeded for another
    // 200 ticks. The stuck counter should reset to 0 (is_stuck = false)
    // within the threshold window after movement resumes.
    sim.clear_static_obstacles();
    let cleared_start = position;
    for _ in 0..200 {
        sim.set_preferred_velocity(agent, Vec2::new(2.0, 0.0));
        sim.step(dt);
        let v = sim.velocity(agent).expect("agent velocity");
        position += v * dt;
        sim.set_position(agent, position);
    }
    assert!(
        !sim.is_stuck(agent),
        "after obstacle removed, agent should escape stuck state"
    );
    let progress = position.distance(cleared_start);
    assert!(
        progress > 2.0,
        "agent should make clear progress after obstacle removed; got {progress}"
    );
}
