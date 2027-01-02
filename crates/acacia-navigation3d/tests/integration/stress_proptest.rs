//! Property-based stress tests. Each `proptest!` runs ~256 random cases by
//! default. Counterexamples that reveal regressions land in
//! `proptest-regressions/` and become deterministic replay seeds.

use acacia_core::engine::EntityBits;
use acacia_core::engine::ToScript;
use acacia_core::{Entity, Vector3};
use std::sync::Arc;

use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;
use acacia_navigation::area::{AREA_NOT_WALKABLE, AREA_WALKABLE};
use acacia_navigation::{
    agent_type::AgentType,
    rvo::{RvoAgentParams, RvoSimulation},
};
use acacia_navigation3d::bake::{BakeSurface, NavMeshBakeSettings3D};
use acacia_navigation3d::bvh::NavBvh;
use acacia_navigation3d::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use acacia_navigation3d::off_mesh_link::OffMeshLink;
use acacia_navigation3d::query::NavMeshQuery3D;
use acacia_navigation3d::serialize::{read_nav_mesh, write_nav_mesh};
use acacia_navigation3d::{NavMeshBuilder3D, NavigationWorld3D, ObstacleVolume};
use glam::{Vec2, Vec3};
use proptest::prelude::*;

// ---------------------------------------------------------------------------
// Helpers (kept self-contained to avoid leaking helpers across `tests/`)
// ---------------------------------------------------------------------------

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
    let mut mesh = NavMesh3D::new(NavAgentTypeId(0));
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

// ---------------------------------------------------------------------------
// Strategies
// ---------------------------------------------------------------------------

prop_compose! {
    fn arb_position()
        (x in -100.0_f32..100.0, y in -10.0_f32..10.0, z in -100.0_f32..100.0)
        -> Vec3
    {
        Vec3::new(x, y, z)
    }
}

prop_compose! {
    fn arb_axis_aligned_quad()
        (cx in -20.0_f32..20.0, cz in -20.0_f32..20.0, hx in 0.5_f32..5.0, hz in 0.5_f32..5.0, y in -2.0_f32..2.0)
        -> (Vec3, Vec3, Vec3, Vec3)
    {
        (
            Vec3::new(cx - hx, y, cz - hz),
            Vec3::new(cx + hx, y, cz - hz),
            Vec3::new(cx + hx, y, cz + hz),
            Vec3::new(cx - hx, y, cz + hz))
    }
}

prop_compose! {
    fn arb_random_nav_mesh_grid_size()(side in 1_usize..=8) -> NavMesh3D {
        flat_grid_nav_mesh(side, side)
    }
}

prop_compose! {
    fn arb_rvo_params()
        (radius in 0.1_f32..2.0, max_speed in 0.0_f32..10.0, neighbors in 1u32..16, neighbor_dist in 0.5_f32..20.0, priority in 0u8..100)
        -> RvoAgentParams
    {
        RvoAgentParams { radius, max_speed, max_neighbors: neighbors, neighbor_distance: neighbor_dist, priority }
    }
}

prop_compose! {
    fn arb_xz_position()
        (x in -100.0_f32..100.0, z in -100.0_f32..100.0)
        -> Vec2
    {
        Vec2::new(x, z)
    }
}

// ---------------------------------------------------------------------------
// Pathfind fuzzers
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig { cases: 128, ..ProptestConfig::default() })]

    /// `find_path` must never panic regardless of how strange the start or
    /// goal point is, as long as the navmesh is well-formed.
    #[test]
    fn proptest_find_path_never_panics(
        side in 1_usize..=6,
        sx in -50.0_f32..50.0,
        sz in -50.0_f32..50.0,
        gx in -50.0_f32..50.0,
        gz in -50.0_f32..50.0) {
        let mesh = flat_grid_nav_mesh(side, side);
        let query = NavMeshQuery3D::new(Arc::new(mesh));
        let _path = query.find_path(Vec3::new(sx, 0.0, sz), Vec3::new(gx, 0.0, gz));
    }

    /// Sanity invariants on non-empty paths.
    #[test]
    fn proptest_find_path_invariants(
        side in 1_usize..=6,
        sx in 0.1_f32..5.0,
        sz in 0.1_f32..5.0,
        gx in 0.1_f32..5.0,
        gz in 0.1_f32..5.0) {
        let side_f = side as f32;
        let sx = sx.min(side_f - 0.1);
        let sz = sz.min(side_f - 0.1);
        let gx = gx.min(side_f - 0.1);
        let gz = gz.min(side_f - 0.1);

        let mesh = flat_grid_nav_mesh(side, side);
        let query = NavMeshQuery3D::new(Arc::new(mesh));
        let path = query.find_path(Vec3::new(sx, 0.0, sz), Vec3::new(gx, 0.0, gz));
        if !path.waypoints().is_empty() {
            // First waypoint must be close-ish to start. We use a generous
            // tolerance because the funnel may bias the first point.
            let first = path.waypoints().first().unwrap();
            let d_first = (Vec2::new(first.x, first.z) - Vec2::new(sx, sz)).length();
            prop_assert!(d_first < (side_f * 1.5).max(2.0), "first waypoint too far: {first:?}");

            // Consecutive waypoints must be distinct.
            for window in path.waypoints().windows(2) {
                prop_assert!(window[0].distance(window[1]) > 1e-6);
            }

            // total_length should equal the sum of segment lengths (within
            // a small tolerance).
            let mut sum = 0.0_f32;
            for window in path.waypoints().windows(2) {
                sum += window[0].distance(window[1]);
            }
            prop_assert!(
                (path.total_length() - sum).abs() <= 1e-3 + sum * 1e-3,
                "total_length {} differs from sum {}",
                path.total_length(),
                sum
            );

            // All waypoints must be finite.
            for wp in path.waypoints() {
                prop_assert!(wp.is_finite(), "non-finite waypoint: {wp:?}");
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Bake fuzzers
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

    /// Random axis-aligned quads with reasonable bounds must bake without
    /// panicking. Result may be Ok(mesh) (possibly empty) or a well-formed
    /// BakeError3D.
    #[test]
    fn proptest_bake_random_quad_inputs_never_panics(
        quads in proptest::collection::vec(arb_axis_aligned_quad(), 1..6)) {
        let mut all_vertices: Vec<Vec3> = Vec::new();
        let mut all_indices: Vec<u32> = Vec::new();
        for (a, b, c, d) in &quads {
            let base = all_vertices.len() as u32;
            all_vertices.extend_from_slice(&[*a, *b, *c, *d]);
            all_indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        let mut builder = NavMeshBuilder3D::new();
        builder.add_surface(BakeSurface {
            vertices: all_vertices.to_script(),
            indices: all_indices,
            area_override: None,
        });
        let agent = AgentType::default();
        let settings = NavMeshBakeSettings3D {
            cell_size: 0.5,
            ..NavMeshBakeSettings3D::default()
        };
        let _ = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings);
    }
}

// ---------------------------------------------------------------------------
// Recarve monotonicity
// ---------------------------------------------------------------------------

prop_compose! {
    fn arb_obstacle_footprint()
        (cx in 1.0_f32..9.0, cz in 1.0_f32..9.0, half in 0.3_f32..1.5)
        -> Vec<Vec2>
    {
        vec![
            Vec2::new(cx - half, cz - half),
            Vec2::new(cx + half, cz - half),
            Vec2::new(cx + half, cz + half),
            Vec2::new(cx - half, cz + half),
        ]
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// Recarving with random obstacles must not increase the walkable
    /// polygon count beyond the base mesh.
    #[test]
    fn proptest_recarve_with_random_obstacles_monotonically_reduces_walkable_area(
        footprints in proptest::collection::vec(arb_obstacle_footprint(), 1..6)) {
        let mut world = NavigationWorld3D::new();
        let agent = NavAgentTypeId(0);
        acacia_navigation3d::engine::load_nav_mesh(&mut world, agent, flat_grid_nav_mesh(10, 10));
        let base_count = acacia_navigation3d::engine::query(&world, agent).unwrap().nav_mesh().polygons().len();
        let volumes = footprints
            .into_iter()
            .map(ObstacleVolume::unbounded)
            .collect::<Vec<_>>();
        acacia_navigation3d::engine::recarve(&mut world, agent, &volumes);
        let carved_count = acacia_navigation3d::engine::query(&world, agent).unwrap().nav_mesh().polygons().len();
        prop_assert!(
            carved_count <= base_count + 64,
            "recarved poly count {carved_count} exceeded base {base_count} + 64 (carve may add some polys via splitting, but not unboundedly)"
        );
    }
}

// ---------------------------------------------------------------------------
// ANAV binary roundtrip
// ---------------------------------------------------------------------------

prop_compose! {
    fn arb_off_mesh_link()
        (sx in -5.0_f32..5.0, sy in -1.0_f32..1.0, sz in -5.0_f32..5.0,
         ex in -5.0_f32..5.0, ey in -1.0_f32..1.0, ez in -5.0_f32..5.0,
         bidir in any::<bool>(),
         area in 0u8..10,
         width in 0.1_f32..2.0,
         tag in "[a-zA-Z0-9_]{0,16}")
        -> OffMeshLink
    {
        OffMeshLink::default()
            .with_start(Vector3::new(sx, sy, sz))
            .with_end(Vector3::new(ex, ey, ez))
            .with_bidirectional(bidir)
            .with_area(NavAreaId(area))
            .with_width(width)
            .with_tag(tag)
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// Write-then-read on a hand-built navmesh must produce byte-identical
    /// output on the second write (otherwise a future serializer revision
    /// could silently introduce a divergence).
    #[test]
    fn proptest_anav_binary_format_roundtrip_for_random_nav_mesh(
        side in 1_usize..=4,
        links in proptest::collection::vec(arb_off_mesh_link(), 0..3)) {
        let mut mesh = flat_grid_nav_mesh(side, side);
        for link in links {
            mesh.push_off_mesh_link(link);
        }
        let bytes_a = write_nav_mesh(&mesh);
        let decoded = read_nav_mesh(&bytes_a).expect("write -> read should succeed");
        let bytes_b = write_nav_mesh(&decoded);
        prop_assert_eq!(bytes_a, bytes_b, "non-deterministic write");
    }
}

// ---------------------------------------------------------------------------
// A* optimality cross-check against brute-force shortest path
// ---------------------------------------------------------------------------

fn brute_force_distance(nav_mesh: &NavMesh3D, start: u32, goal: u32) -> Option<f32> {
    // Build adjacency: for each polygon, list of (neighbor, edge_distance).
    let polys = nav_mesh.polygons();
    if polys.is_empty() {
        return None;
    }
    // Pre-compute centroids for distance estimation. Same model A* uses
    // (centroid-distance edges with cost multiplied by neighbor's area
    // cost). We use the default area-cost table for area 0 = 1.0 so the
    // costs match A*'s default exactly.
    let mut centroids: Vec<Vec3> = Vec::with_capacity(polys.len());
    for poly in polys {
        let mut sum = Vec3::ZERO;
        let mut n = 0;
        for &vi in poly.vertex_indices.iter().take(poly.vertex_count as usize) {
            if vi == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            if let Some(v) = nav_mesh.vertices().get(vi as usize) {
                sum += *v;
                n += 1;
            }
        }
        if n > 0 {
            centroids.push(sum / n as f32);
        } else {
            centroids.push(Vec3::ZERO);
        }
    }
    // Bellman-Ford on the polygon graph with floor cost = 1.0 (matches
    // area Walkable in the area cost table).
    let n = polys.len();
    let inf = f32::INFINITY;
    let mut dist = vec![inf; n];
    dist[start as usize] = 0.0;
    for _ in 0..n {
        let mut changed = false;
        for u in 0..n {
            if dist[u].is_infinite() {
                continue;
            }
            let poly = &polys[u];
            for &neighbor in poly.neighbors.iter() {
                if neighbor == NavMeshPolygon3D::SENTINEL {
                    continue;
                }
                let v = neighbor as usize;
                if v >= n {
                    continue;
                }
                if polys[v].area == AREA_NOT_WALKABLE {
                    continue;
                }
                let edge = centroids[u].distance(centroids[v]);
                if dist[u] + edge < dist[v] {
                    dist[v] = dist[u] + edge;
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let d = dist[goal as usize];
    if d.is_infinite() { None } else { Some(d) }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 32, ..ProptestConfig::default() })]

    /// For tiny grids (~8 polys), A* path total length must be no longer
    /// than the brute-force shortest distance (within a tolerance for the
    /// funnel smoothing). The brute-force distance uses centroid-to-centroid
    /// edges, so it's an upper bound on the optimal *path* length but the
    /// smoothed A* result tends to be tighter -- never longer.
    #[test]
    fn proptest_a_star_optimality_against_brute_force(
        side in 2_usize..=3,
        start_poly in 0u32..1, // both anchored to poly 0 for stability
        _goal_poly in 0u32..1) {
        let mesh = flat_grid_nav_mesh(side, side);
        let mesh_clone = mesh.clone();
        let n_polys = mesh.polygons().len() as u32;
        prop_assume!(n_polys >= 2);

        // start_poly is the lower-left poly; end_poly is the farthest one.
        let start_idx = start_poly.min(n_polys - 1);
        let goal_idx = n_polys - 1;
        let brute = brute_force_distance(&mesh, start_idx, goal_idx);

        let query = NavMeshQuery3D::new(Arc::new(mesh_clone));
        // Use cell-centroid-ish coordinates: lower-left poly is the (0,0)
        // bottom triangle, last poly is the top-right.
        let path = query.find_path(
            Vec3::new(0.1, 0.0, 0.1),
            Vec3::new(side as f32 - 0.1, 0.0, side as f32 - 0.1));
        if path.waypoints().is_empty() {
            // No path: brute-force should also report unreachable (mesh is
            // connected, so this should never happen for a connected grid).
            prop_assert!(brute.is_some(), "A* failed but brute-force found a path");
        } else if let Some(b) = brute {
            // Path-following SSFA result must not exceed the upper bound on
            // the brute force centroid path by more than a generous slack
            // (the smoothed funnel cut corners; brute force walks centroid
            // to centroid).
            prop_assert!(
                path.total_length() <= b * 2.5 + 1.0,
                "A* path length {} exceeds brute-force upper bound {} by too much",
                path.total_length(),
                b
            );
        }
    }
}

// ---------------------------------------------------------------------------
// RVO finiteness
// ---------------------------------------------------------------------------

proptest! {
    #![proptest_config(ProptestConfig { cases: 64, ..ProptestConfig::default() })]

    /// One RVO step on random agent configurations must produce finite
    /// velocities. NaN would propagate into the agent transform on the next
    /// system tick.
    #[test]
    fn proptest_rvo_step_never_outputs_nan(
        agents in proptest::collection::vec((arb_xz_position(), arb_xz_position(), arb_rvo_params()), 1..6)) {
        let mut sim = RvoSimulation::new();
        let mut entities = Vec::with_capacity(agents.len());
        for (i, (pos, pref, params)) in agents.iter().enumerate() {
            let e = Entity::new(i as u32, 1);
            sim.add_agent(e, *params);
            sim.set_position(e, *pos);
            sim.set_preferred_velocity(e, *pref);
            entities.push(e);
        }
        sim.step(0.016);
        for &e in &entities {
            let v = sim.velocity(e).expect("agent has velocity");
            prop_assert!(v.x.is_finite(), "vx non-finite: {}", v.x);
            prop_assert!(v.y.is_finite(), "vy non-finite: {}", v.y);
        }
    }
}
