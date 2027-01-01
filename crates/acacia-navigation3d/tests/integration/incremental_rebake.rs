//! Integration tests for incremental navmesh rebake. Covers the eight
//! required incremental navigation scenarios:
//!
//! * Equivalence on full coverage -- a dirty AABB that covers the input
//!   footprint produces the same mesh a full bake would.
//! * Localized change -- a small obstacle inside an otherwise flat surface
//!   replaces the affected polygons while leaving the rest preserved.
//! * Seam neighbor links -- polygons straddling the dirty boundary keep
//!   valid neighbor pointers (or border edges) after stitching.
//! * Cluster index preserved -- every polygon ends up in some cluster and a
//!   path can cross the seam.
//! * Pathfinding round-trip -- A* from one side of the seam to the other
//!   produces a contiguous polygon walk.
//! * Larger-than-input AABB -- behaves like a full bake.
//! * Empty / zero-volume dirty AABB -- returns the existing mesh unchanged.
//! * ANAV serialize round-trip -- the result deserializes intact.

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Aabb3D, Quaternion, Vector3};
use acacia_navigation::agent_type::AgentType;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::AREA_WALKABLE;
use acacia_navigation3d::ObstacleShape3D;
use acacia_navigation3d::bake::{BakeObstacle, BakeSurface, NavMeshBakeSettings3D, NavMeshBuilder3D, rebake_region};
use acacia_navigation3d::query::NavMeshQuery3D;
use acacia_navigation3d::serialize::{read_nav_mesh, write_nav_mesh};
use acacia_navigation3d::{NavBvh, NavMesh3D, NavMeshPolygon3D};
use glam::Vec3;
use std::sync::Arc;

/// Build a flat XZ quad at `y=0`. Upward-facing winding so the slope filter
/// classifies it walkable under the default agent.
fn quad_surface(corner: Vec3, size: f32) -> BakeSurface {
    let v0 = Vec3::new(corner.x, corner.y, corner.z);
    let v1 = Vec3::new(corner.x + size, corner.y, corner.z);
    let v2 = Vec3::new(corner.x + size, corner.y, corner.z + size);
    let v3 = Vec3::new(corner.x, corner.y, corner.z + size);
    BakeSurface {
        vertices: vec![v0.to_script(), v1.to_script(), v2.to_script(), v3.to_script()],
        indices: vec![0, 2, 1, 0, 3, 2],
        area_override: None,
    }
}

fn small_grid_settings() -> NavMeshBakeSettings3D {
    NavMeshBakeSettings3D {
        cell_size: 1.0,
        cell_height: 0.2,
        min_region_area: 4,
        merge_region_area: 8,
        max_edge_length: 12.0,
        max_simplification_error: 1.3,
        max_verts_per_poly: 6,
        detail_sample_distance: 6.0,
        detail_sample_max_error: 1.0,
        bounds: None,
        two_sided_surfaces: false,
    }
}

#[test]
fn rebake_full_coverage_matches_full_bake() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 10.0));
    let agent = AgentType::default();
    let settings = small_grid_settings();
    let initial = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("initial bake");

    // Dirty AABB covers the entire input footprint -- the rebake must fall
    // back to a full bake and produce something identical to a fresh bake
    // from scratch.
    let big = Aabb3D::from_min_max(Vector3::new(-100.0, -100.0, -100.0), Vector3::new(100.0, 100.0, 100.0));
    let rebake = rebake_region(&builder, &agent, &settings, &initial, big).expect("rebake");
    let fresh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("fresh bake");
    assert_eq!(
        rebake.polygons().len(),
        fresh.polygons().len(),
        "full-coverage rebake should produce the same polygon count as a full bake"
    );
    assert_eq!(rebake.vertices().len(), fresh.vertices().len());
    // Polygon-by-polygon equality: vertex_count and area must match. Vertex
    // index ordering should match too because the underlying bake is
    // deterministic.
    for (rp, fp) in rebake.polygons().iter().zip(fresh.polygons().iter()) {
        assert_eq!(rp.vertex_count, fp.vertex_count);
        assert_eq!(rp.area, fp.area);
        assert_eq!(rp.vertex_indices, fp.vertex_indices);
    }
}

#[test]
fn rebake_with_obstacle_carves_only_dirty_region() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 20.0));
    let agent = AgentType::default();
    let settings = small_grid_settings();
    let initial = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("initial bake");
    // Snapshot the polygon centroids that lie outside the planned dirty
    // rectangle. After the rebake, those centroids must still be reachable
    // (the polygons outside the dirty region must be preserved).
    let outside_centroid = Vec3::new(2.5, 0.0, 2.5);
    let initial_query = NavMeshQuery3D::new(Arc::new(initial.clone()));
    let outside_hit_before = initial_query
        .sample_position(outside_centroid, 1.0)
        .expect("sample outside");

    // Add an obstacle near the middle of the surface and rebake just the
    // surrounding region.
    builder.add_obstacle(BakeObstacle {
        shape: ObstacleShape3D::Box {
            half_extents: Vector3::new(1.0, 1.0, 1.0),
        },
        transform: (Vector3::new(10.0, 0.5, 10.0), Quaternion::IDENTITY),
    });
    let dirty = Aabb3D::from_min_max(Vector3::new(7.0, -1.0, 7.0), Vector3::new(13.0, 2.0, 13.0));
    let after = rebake_region(&builder, &agent, &settings, &initial, dirty).expect("rebake");

    // Outside-the-dirty-rect sample is still valid.
    let after_query = NavMeshQuery3D::new(Arc::new(after.clone()));
    let outside_hit_after = after_query
        .sample_position(outside_centroid, 1.0)
        .expect("outside still walkable after rebake");
    assert!(
        (outside_hit_before.position - outside_hit_after.position).length() < 0.5,
        "outside sample shifted unexpectedly: before {:?} after {:?}",
        outside_hit_before.position,
        outside_hit_after.position
    );

    // The obstacle center must not return a hit any more (the partial bake
    // saw the obstacle and dropped its column).
    let carved_hit = after_query.sample_position(Vec3::new(10.0, 0.0, 10.0), 0.5);
    assert!(
        carved_hit.is_none(),
        "obstacle should carve the dirty region; sample_position returned {carved_hit:?}"
    );
}

#[test]
fn rebake_keeps_seam_neighbor_links_valid() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 20.0));
    let agent = AgentType::default();
    let settings = small_grid_settings();
    let initial = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("initial bake");

    // Rebake a sub-rect. The resulting mesh must have a valid
    // neighbor->reverse-neighbor relationship on every interior edge.
    let dirty = Aabb3D::from_min_max(Vector3::new(5.0, -1.0, 5.0), Vector3::new(15.0, 1.0, 15.0));
    let after = rebake_region(&builder, &agent, &settings, &initial, dirty).expect("rebake");
    assert_valid_neighbor_graph(&after);
}

#[test]
fn rebake_preserves_cluster_index() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 30.0));
    let agent = AgentType::default();
    let settings = small_grid_settings();
    let initial = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("initial bake");
    let dirty = Aabb3D::from_min_max(Vector3::new(10.0, -1.0, 10.0), Vector3::new(20.0, 1.0, 20.0));
    let after = rebake_region(&builder, &agent, &settings, &initial, dirty).expect("rebake");

    // Every polygon must have a cluster id assigned (not CLUSTER_NONE).
    let cluster_ids = after.cluster_ids();
    assert_eq!(cluster_ids.len(), after.polygons().len());
    for (i, &c) in cluster_ids.iter().enumerate() {
        assert_ne!(c, u16::MAX, "polygon {} ended up without a cluster after rebake", i);
    }
    assert!(after.cluster_count() > 0, "cluster_count must be > 0");
}

#[test]
fn rebake_pathfinding_round_trip_across_seam() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 30.0));
    let agent = AgentType::default();
    let settings = small_grid_settings();
    let initial = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("initial bake");
    let dirty = Aabb3D::from_min_max(Vector3::new(10.0, -1.0, 10.0), Vector3::new(20.0, 1.0, 20.0));
    let after = rebake_region(&builder, &agent, &settings, &initial, dirty).expect("rebake");

    // Find a path from one side of the seam to the other. The path must
    // exist and consist of contiguous waypoints. We then walk those
    // waypoints through `sample_position` to recover the polygon at each
    // point and assert that every consecutive pair lives in the same
    // navmesh.
    let start = Vec3::new(2.0, 0.0, 15.0);
    let goal = Vec3::new(25.0, 0.0, 15.0);
    let query = NavMeshQuery3D::new(Arc::new(after.clone()));
    let path = query.find_path(start, goal);
    assert!(!path.is_empty(), "cross-seam path should exist on a flat carved mesh");
    assert!(
        path.is_complete(),
        "cross-seam path should reach the goal (got partial path)"
    );

    // Every waypoint must land on a real polygon in the stitched mesh.
    for wp in path.waypoints() {
        let hit = query
            .sample_position(wp.to_glam(), 1.0)
            .expect("waypoint should sample to a polygon");
        assert!(
            (hit.position - *wp).length() < 1.0,
            "waypoint {wp:?} sampled to {:?}; off-mesh after stitch?",
            hit.position
        );
    }
}

#[test]
fn rebake_with_larger_than_input_aabb_falls_back_to_full_bake() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 5.0));
    let agent = AgentType::default();
    let settings = small_grid_settings();
    let initial = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("initial bake");

    // Dirty AABB many times larger than the input -- must still produce a
    // working mesh equivalent to a full bake.
    let huge = Aabb3D::from_min_max(
        Vector3::new(-1000.0, -1000.0, -1000.0),
        Vector3::new(1000.0, 1000.0, 1000.0),
    );
    let after = rebake_region(&builder, &agent, &settings, &initial, huge).expect("rebake");
    let fresh = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("fresh bake");
    assert_eq!(after.polygons().len(), fresh.polygons().len());
}

#[test]
fn rebake_with_empty_aabb_returns_existing_unchanged() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 10.0));
    let agent = AgentType::default();
    let settings = small_grid_settings();
    let initial = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("initial bake");

    // Inverted box (min > max on each axis).
    let empty = Aabb3D::new(Vector3::new(10.0, 10.0, 10.0), Vector3::new(-10.0, -10.0, -10.0));
    let after = rebake_region(&builder, &agent, &settings, &initial, empty).expect("rebake");
    assert_eq!(after.polygons().len(), initial.polygons().len());
    assert_eq!(after.vertices().len(), initial.vertices().len());
}

#[test]
fn rebake_with_zero_volume_aabb_returns_existing_unchanged() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 10.0));
    let agent = AgentType::default();
    let settings = small_grid_settings();
    let initial = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("initial bake");

    // Degenerate: min == max.
    let degenerate = Aabb3D::from_min_max(Vector3::new(5.0, 0.0, 5.0), Vector3::new(5.0, 0.0, 5.0));
    let after = rebake_region(&builder, &agent, &settings, &initial, degenerate).expect("rebake");
    assert_eq!(after.polygons().len(), initial.polygons().len());
}

#[test]
fn rebake_result_anav_round_trip() {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 15.0));
    let agent = AgentType::default();
    let settings = small_grid_settings();
    let initial = acacia_navigation3d::engine::builder_bake(&builder, &agent, &settings).expect("initial bake");

    builder.add_obstacle(BakeObstacle {
        shape: ObstacleShape3D::Box {
            half_extents: Vector3::new(0.5, 1.0, 0.5),
        },
        transform: (Vector3::new(7.5, 0.5, 7.5), Quaternion::IDENTITY),
    });
    let dirty = Aabb3D::from_min_max(Vector3::new(5.0, -1.0, 5.0), Vector3::new(10.0, 2.0, 10.0));
    let after = rebake_region(&builder, &agent, &settings, &initial, dirty).expect("rebake");

    let bytes = write_nav_mesh(&after);
    let restored = read_nav_mesh(&bytes).expect("anav decode");
    assert_eq!(restored.polygons().len(), after.polygons().len());
    assert_eq!(restored.vertices().len(), after.vertices().len());
    assert_eq!(restored.cluster_count(), after.cluster_count());
}

/// A navmesh holding one hand-made rectangle at `y = 0` spanning `min` to
/// `max` in XZ. A rebake over a 20 m floor shows whether the rectangle was
/// kept, clipped or dropped.
fn marker_mesh(min: (f32, f32), max: (f32, f32)) -> NavMesh3D {
    let vertices = vec![
        Vec3::new(min.0, 0.0, min.1),
        Vec3::new(max.0, 0.0, min.1),
        Vec3::new(max.0, 0.0, max.1),
        Vec3::new(min.0, 0.0, max.1),
    ];
    let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
    vertex_indices[..4].copy_from_slice(&[0, 1, 2, 3]);
    let polygons = vec![NavMeshPolygon3D {
        vertex_indices,
        vertex_count: 4,
        area: AREA_WALKABLE,
        ..Default::default()
    }];
    let bvh = NavBvh::build(&polygons, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId(0));
    mesh.set_for_test(vertices, polygons, vec![AREA_WALKABLE], bvh);
    mesh
}

fn rebake_marker_over_floor(marker: &NavMesh3D, dirty: Aabb3D) -> NavMesh3D {
    let mut builder = NavMeshBuilder3D::new();
    builder.add_surface(quad_surface(Vec3::ZERO, 20.0));
    rebake_region(&builder, &AgentType::default(), &small_grid_settings(), marker, dirty).expect("rebake")
}

#[test]
fn rebake_keeps_a_polygon_beside_the_dirty_region_verbatim() {
    let marker = marker_mesh((1.25, 3.75), (2.75, 5.25));
    let dirty = Aabb3D::from_min_max(Vector3::new(12.0, -1.0, -1.0), Vector3::new(16.0, 1.0, 21.0));

    let after = rebake_marker_over_floor(&marker, dirty);

    let kept = after.polygons().iter().any(|poly| {
        poly.vertex_indices[..poly.vertex_count as usize]
            .iter()
            .map(|&index| after.vertices()[index as usize])
            .eq(marker.vertices().iter().copied())
    });
    assert!(kept, "the marker 9 m left of the dirty region must stay as it was");
}

#[test]
fn rebake_keeps_the_part_of_a_straddling_polygon_outside_the_dirty_region() {
    // The marker reaches from z = 2 into the dirty region, which starts at z = 4.
    let marker = marker_mesh((13.0, 2.0), (15.0, 6.0));
    let dirty = Aabb3D::from_min_max(Vector3::new(12.0, -1.0, 4.0), Vector3::new(16.0, 1.0, 21.0));

    let after = rebake_marker_over_floor(&marker, dirty);

    let probe = Vec3::new(14.0, 0.0, 3.0);
    let hit = NavMeshQuery3D::new(Arc::new(after))
        .sample_position(probe, 0.1)
        .expect("the marker's part below z = 4 survives");
    assert!(
        (hit.position.to_glam() - probe).length() < 1e-4,
        "hit at {:?}",
        hit.position
    );
}

/// Walk every active polygon edge in `mesh`. For each edge, assert that
/// either the slot is `SENTINEL` (border edge) or the neighbor polygon
/// has a matching edge pointing back to this polygon.
fn assert_valid_neighbor_graph(mesh: &acacia_navigation3d::NavMesh3D) {
    let polygons = mesh.polygons();
    for (pi, poly) in polygons.iter().enumerate() {
        let n = poly.vertex_count as usize;
        for (e, &neighbor) in poly.neighbors[..n].iter().enumerate() {
            if neighbor == NavMeshPolygon3D::SENTINEL {
                continue;
            }
            let neighbor_idx = neighbor as usize;
            assert!(
                neighbor_idx < polygons.len(),
                "polygon {pi} edge {e} has out-of-range neighbor {neighbor}"
            );
            let n_poly = &polygons[neighbor_idx];
            let back = n_poly.neighbors.iter().any(|&nn| nn as usize == pi);
            assert!(
                back,
                "polygon {pi} edge {e} -> {neighbor_idx}, but neighbor doesn't point back: {:?}",
                n_poly.neighbors
            );
        }
    }
}
