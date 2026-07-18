use super::*;

/// Single-cluster fixture: a tiny mesh with one cluster only. Hierarchical
/// pathfinder should not detour through abstract A*.
#[test]
fn single_cluster_mesh_paths_directly() {
    let _guard = counter_lock();
    let mesh = bake_flat_quad(2.0);
    assert!(
        mesh.cluster_count() <= 4,
        "expected very few clusters on a tiny quad, got {}",
        mesh.cluster_count()
    );
    let query = NavMeshQuery::new(Arc::new(mesh));
    let start = Vec3::new(0.1, 0.0, 0.1);
    let goal = Vec3::new(1.9, 0.0, 1.9);
    let path = query.find_path(start, goal);
    assert!(!path.is_empty());
    assert!(path.is_complete());
    let direct = start.distance(goal);
    let length = path.total_length();
    assert!(
        (length - direct).abs() < 0.5,
        "single-cluster path detoured: length {length} vs direct {direct}"
    );
}

/// Funnel correctness: hierarchical output, after the funnel runs, must be
/// geometrically identical to flat-A* + funnel on the same mesh. The test
/// uses a manually-clustered chain so the hierarchical path actually crosses
/// clusters and exercises the segment-concat logic.
#[test]
fn funnel_output_matches_flat_a_star_chain() {
    // Acquire the counter lock so the counter assertions in other tests are
    // not perturbed by the find_path calls below.
    let _guard = counter_lock();
    // Two meshes: same geometry, but one has the cluster pass forced into 3
    // clusters and the other into 1 cluster. The funnel-smoothed waypoints
    // should match within float epsilon.
    let mut flat_mesh = NavMesh::new(0);
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(1.0, 0.0, 1.0),
        Vec3::new(2.0, 0.0, 0.0),
    ];
    let polys = vec![
        make_triangle(
            [0, 1, 2],
            [NavMeshPolygon::SENTINEL, 1, NavMeshPolygon::SENTINEL],
        ),
        make_triangle([1, 3, 2], [2, NavMeshPolygon::SENTINEL, 0]),
        make_triangle(
            [1, 4, 3],
            [NavMeshPolygon::SENTINEL, NavMeshPolygon::SENTINEL, 1],
        ),
    ];
    let bvh_funnel = acacia_navigation::NavBvh::build(&polys, &vertices);
    flat_mesh.set_for_test(
        vertices.clone(),
        polys.clone(),
        vec![acacia_navigation::AREA_WALKABLE; 3],
        bvh_funnel,
    );
    // Default BFS lumps all three into one cluster (they're connected and
    // tiny). That gives us the "flat" baseline.
    let mut hier_mesh = flat_mesh.clone();
    force_clusters(&mut hier_mesh, &[0, 1, 2]);

    let q_flat = NavMeshQuery::new(Arc::new(flat_mesh));
    let q_hier = NavMeshQuery::new(Arc::new(hier_mesh));

    let start = Vec3::new(0.2, 0.0, 0.2);
    let goal = Vec3::new(1.5, 0.0, 0.25);

    let flat_path = q_flat.find_path(start, goal);
    let hier_path = q_hier.find_path(start, goal);

    assert!(!flat_path.is_empty());
    assert!(!hier_path.is_empty());
    let flat_wps = flat_path.waypoints();
    let hier_wps = hier_path.waypoints();
    assert_eq!(
        flat_wps.len(),
        hier_wps.len(),
        "waypoint counts differ: flat {flat_wps:?} hier {hier_wps:?}"
    );
    for (a, b) in flat_wps.iter().zip(hier_wps.iter()) {
        assert!(
            a.distance(*b) < 1e-3,
            "waypoint mismatch: flat {a:?} hier {b:?}"
        );
    }
    assert!(
        (flat_path.total_length() - hier_path.total_length()).abs() < 1e-3,
        "total length mismatch: flat {} hier {}",
        flat_path.total_length(),
        hier_path.total_length()
    );
}

/// Strict equivalence test: take a baked multi-cluster mesh and compare the
/// hierarchical-pathfinder NavPath against a hand-forced single-cluster
/// version of the same mesh (which is equivalent to running flat A*). The
/// total length must be within 1e-3 world units across a grid of queries.
#[test]
fn hierarchical_equals_flat_on_baked_mesh_grid() {
    let _guard = counter_lock();
    let mesh = bake_dumbbell();
    // Build a "flat" companion by overriding all polygons to one cluster.
    let mut flat_mesh = mesh.clone();
    let one_cluster_ids: Vec<u16> = vec![0; flat_mesh.polygons().len()];
    force_clusters(&mut flat_mesh, &one_cluster_ids);
    assert_eq!(flat_mesh.cluster_count(), 1);

    let q_hier = NavMeshQuery::new(Arc::new(mesh));
    let q_flat = NavMeshQuery::new(Arc::new(flat_mesh));

    let mut max_delta = 0.0_f32;
    let mut total_paths = 0usize;
    let cross_count_before = hpa_counters().cross_cluster_hits;
    let queries = [
        (Vec3::new(2.0, 0.0, 2.0), Vec3::new(78.0, 0.0, 78.0)),
        (Vec3::new(2.0, 0.0, 40.0), Vec3::new(78.0, 0.0, 40.0)),
        (Vec3::new(40.0, 0.0, 2.0), Vec3::new(40.0, 0.0, 78.0)),
        (Vec3::new(10.0, 0.0, 10.0), Vec3::new(70.0, 0.0, 70.0)),
        (Vec3::new(20.0, 0.0, 5.0), Vec3::new(60.0, 0.0, 75.0)),
        (Vec3::new(5.0, 0.0, 50.0), Vec3::new(60.0, 0.0, 10.0)),
    ];
    for (start, goal) in queries {
        let p_hier = q_hier.find_path(start, goal);
        let p_flat = q_flat.find_path(start, goal);
        assert!(
            !p_hier.is_empty(),
            "hier path empty for {start:?} -> {goal:?}"
        );
        assert!(
            !p_flat.is_empty(),
            "flat path empty for {start:?} -> {goal:?}"
        );
        let delta = (p_hier.total_length() - p_flat.total_length()).abs();
        max_delta = max_delta.max(delta);
        total_paths += 1;
    }
    let cross_count_after = hpa_counters().cross_cluster_hits;
    eprintln!(
        "equivalence: {} queries, max length delta = {} world units, cross-cluster dispatches = {}",
        total_paths,
        max_delta,
        cross_count_after - cross_count_before
    );
    // We expect the hierarchical pathfinder to have actually taken the
    // cross-cluster path on at least some queries (the dumbbell has >=2
    // clusters).
    assert!(
        cross_count_after > cross_count_before,
        "expected at least one cross-cluster dispatch, got 0"
    );
    let _ = cross_count_before;
    // 1e-3 world unit tolerance: each centroid distance accumulates a few
    // ULPs of floating-point error per segment.
    assert!(
        max_delta < 1e-3,
        "hier vs flat path length differs by {max_delta} (>1e-3)"
    );
}

/// ANAV round-trip: baked mesh with clusters survives a serialize/deserialize
/// cycle. The reloaded navmesh exposes the same cluster index.
#[test]
fn anav_roundtrip_preserves_clusters() {
    let mesh = bake_dumbbell();
    let bytes = write_navmesh(&mesh);
    let decoded = read_navmesh(&bytes).expect("dumbbell blob decodes");
    assert_eq!(mesh.cluster_count(), decoded.cluster_count());
    assert_eq!(mesh.cluster_ids(), decoded.cluster_ids());
    assert_eq!(
        mesh.cluster_portals().len(),
        decoded.cluster_portals().len()
    );
    for (a, b) in mesh
        .cluster_portals()
        .iter()
        .zip(decoded.cluster_portals().iter())
    {
        assert_eq!(a.from_cluster, b.from_cluster);
        assert_eq!(a.to_cluster, b.to_cluster);
        assert_eq!(a.from_polygon, b.from_polygon);
        assert_eq!(a.to_polygon, b.to_polygon);
        assert!(a.midpoint.distance(b.midpoint) < 1e-5);
    }
}
