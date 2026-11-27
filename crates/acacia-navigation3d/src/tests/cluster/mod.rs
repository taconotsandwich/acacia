use super::*;
use crate::navmesh::NavMeshPolygon3D;
use acacia_navigation::area::AREA_WALKABLE;

fn make_triangle(verts: [u32; 3], neighbors: [u32; 3]) -> NavMeshPolygon3D {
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
        area: AREA_WALKABLE,
    }
}

/// Two triangles sharing an edge produce one cluster and no portals.
#[test]
fn two_polys_share_cluster_no_portals() {
    let mut mesh = NavMesh3D::new(0);
    mesh.vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(1.0, 0.0, 1.0),
    ];
    mesh.polygons = vec![
        make_triangle(
            [0, 1, 2],
            [NavMeshPolygon3D::SENTINEL, 1, NavMeshPolygon3D::SENTINEL],
        ),
        make_triangle(
            [1, 3, 2],
            [NavMeshPolygon3D::SENTINEL, NavMeshPolygon3D::SENTINEL, 0],
        ),
    ];
    mesh.area_ids = vec![AREA_WALKABLE, AREA_WALKABLE];
    rebuild_clusters_and_portals(&mut mesh);
    assert_eq!(mesh.cluster_count, 1);
    assert_eq!(mesh.cluster_ids, vec![0, 0]);
    assert!(mesh.cluster_portals.is_empty());
}

/// Disconnected polys live in different clusters. No portals because they
/// share no edges.
#[test]
fn disconnected_polys_get_separate_clusters() {
    let mut mesh = NavMesh3D::new(0);
    mesh.vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(10.0, 0.0, 10.0),
        Vec3::new(11.0, 0.0, 10.0),
        Vec3::new(10.0, 0.0, 11.0),
    ];
    mesh.polygons = vec![
        make_triangle(
            [0, 1, 2],
            [
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
            ],
        ),
        make_triangle(
            [3, 4, 5],
            [
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
            ],
        ),
    ];
    mesh.area_ids = vec![AREA_WALKABLE; 2];
    rebuild_clusters_and_portals(&mut mesh);
    // Tiny mesh: merge_small_clusters leaves isolated single clusters
    // alone (they have no neighbors to merge into), so we still see two
    // clusters.
    assert_eq!(mesh.cluster_count, 2);
    assert_eq!(mesh.cluster_ids.len(), 2);
    // Both polygons land in different clusters.
    assert_ne!(mesh.cluster_ids[0], mesh.cluster_ids[1]);
    // No portals because the polygons share no edge.
    assert!(mesh.cluster_portals.is_empty());
}

/// Two clusters joined by a single shared edge: portal graph has one
/// portal in each direction.
#[test]
fn forced_two_cluster_partition_emits_portals_both_ways() {
    let mut mesh = NavMesh3D::new(0);
    mesh.vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(1.0, 0.0, 1.0),
    ];
    mesh.polygons = vec![
        make_triangle(
            [0, 1, 2],
            [NavMeshPolygon3D::SENTINEL, 1, NavMeshPolygon3D::SENTINEL],
        ),
        make_triangle(
            [1, 3, 2],
            [NavMeshPolygon3D::SENTINEL, NavMeshPolygon3D::SENTINEL, 0],
        ),
    ];
    mesh.area_ids = vec![AREA_WALKABLE; 2];
    // Force two clusters manually instead of going through the BFS.
    mesh.cluster_ids = vec![0, 1];
    mesh.cluster_count = 2;
    build_portal_graph(&mut mesh);
    assert_eq!(mesh.cluster_portals.len(), 2);
    // Each portal references the correct polygons / midpoint.
    for portal in &mesh.cluster_portals {
        assert!(portal.from_cluster != portal.to_cluster);
        assert!(portal.midpoint.distance(Vec3::new(0.5, 0.0, 0.5)) < 1e-5);
    }
    // portals_from returns the right slice.
    mesh.cluster_portal_offsets = vec![0, 1, 2];
    let from0 = mesh.portals_from(0);
    let from1 = mesh.portals_from(1);
    assert_eq!(from0.len(), 1);
    assert_eq!(from1.len(), 1);
    assert_eq!(from0[0].from_cluster, 0);
    assert_eq!(from0[0].to_cluster, 1);
    assert_eq!(from1[0].from_cluster, 1);
    assert_eq!(from1[0].to_cluster, 0);
}

/// The abstract search names portals by their index in `cluster_portals`, so
/// the index range for a cluster must address exactly the portals
/// `portals_from` returns, and stay empty for a cluster outside the table.
#[test]
fn portal_indices_from_address_the_portals_from_slice() {
    let mut mesh = NavMesh3D::new(0);
    let portal = |from_cluster, to_cluster| ClusterPortal {
        from_cluster,
        to_cluster,
        from_polygon: 0,
        to_polygon: 0,
        midpoint: Vec3::ZERO,
    };
    mesh.cluster_portals = vec![portal(0, 1), portal(0, 2), portal(1, 0), portal(2, 0)];
    mesh.cluster_portal_offsets = vec![0, 2, 3, 4];
    mesh.cluster_count = 3;

    assert_eq!(mesh.portal_indices_from(0), 0..2);
    assert_eq!(mesh.portal_indices_from(1), 2..3);
    assert_eq!(mesh.portal_indices_from(2), 3..4);
    assert_eq!(mesh.portal_indices_from(3), 0..0);
    for cluster in 0..3 {
        let indexed: Vec<_> = mesh
            .portal_indices_from(cluster)
            .map(|index| &mesh.cluster_portals[index])
            .collect();
        let sliced: Vec<_> = mesh.portals_from(cluster).iter().collect();
        assert_eq!(indexed, sliced, "cluster {cluster}");
    }

    // A corrupt offset table past the end of the portals is empty, not a panic.
    mesh.cluster_portal_offsets = vec![0, 9];
    assert_eq!(mesh.portal_indices_from(0), 0..0);
    assert!(mesh.portals_from(0).is_empty());
}
