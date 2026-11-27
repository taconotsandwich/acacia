use super::*;
use crate::navmesh::NavMeshPolygon3D;
use acacia_navigation::area::{AREA_NOT_WALKABLE, AREA_WALKABLE, COST_NOT_WALKABLE, COST_WALKABLE};

fn default_costs() -> [f32; MAX_AREAS] {
    let mut costs = [1.0; MAX_AREAS];
    costs[AREA_WALKABLE as usize] = COST_WALKABLE;
    costs[AREA_NOT_WALKABLE as usize] = COST_NOT_WALKABLE;
    costs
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

/// Mesh that is forced into two clusters by hand so we exercise the
/// abstract-search path without depending on the cluster-size heuristic.
fn two_cluster_mesh() -> NavMesh3D {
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
            AREA_WALKABLE,
        ),
        make_triangle(
            [1, 3, 2],
            [NavMeshPolygon3D::SENTINEL, NavMeshPolygon3D::SENTINEL, 0],
            AREA_WALKABLE,
        ),
    ];
    mesh.area_ids = vec![AREA_WALKABLE, AREA_WALKABLE];
    // Force two clusters.
    mesh.cluster_ids = vec![0, 1];
    mesh.cluster_count = 2;
    crate::cluster::rebuild_portal_graph_for_test(&mut mesh);
    mesh
}

#[test]
fn finds_two_polygon_corridor_across_clusters() {
    let mesh = two_cluster_mesh();
    let costs = default_costs();
    let corridor = find_corridor(
        &mesh,
        &costs,
        0,
        Vec3::new(0.1, 0.0, 0.1),
        1,
        Vec3::new(0.9, 0.0, 0.9),
    );
    assert_eq!(corridor.polygons, vec![0, 1]);
    assert!(corridor.cost > 0.0);
}

#[test]
fn same_polygon_returns_single_polygon_corridor() {
    let mesh = two_cluster_mesh();
    let costs = default_costs();
    let corridor = find_corridor(
        &mesh,
        &costs,
        0,
        Vec3::new(0.1, 0.0, 0.1),
        0,
        Vec3::new(0.2, 0.0, 0.2),
    );
    assert_eq!(corridor.polygons, vec![0]);
}

#[test]
fn unreachable_returns_empty() {
    // Two disconnected polys, in different clusters via the natural BFS
    // -- abstract search has no path.
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(10.0, 0.0, 10.0),
        Vec3::new(11.0, 0.0, 10.0),
        Vec3::new(10.0, 0.0, 11.0),
    ];
    let polys = vec![
        make_triangle(
            [0, 1, 2],
            [
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
            ],
            AREA_WALKABLE,
        ),
        make_triangle(
            [3, 4, 5],
            [
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
            ],
            AREA_WALKABLE,
        ),
    ];
    let area_ids = vec![AREA_WALKABLE; 2];
    let mut mesh = NavMesh3D::new(0);
    mesh.vertices = vertices;
    mesh.polygons = polys;
    mesh.area_ids = area_ids;
    crate::cluster::rebuild_clusters_and_portals(&mut mesh);
    let costs = default_costs();
    let corridor = find_corridor(&mesh, &costs, 0, Vec3::ZERO, 1, Vec3::new(10.5, 0.0, 10.5));
    assert!(corridor.polygons.is_empty());
}
