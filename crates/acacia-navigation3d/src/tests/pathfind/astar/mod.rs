use super::*;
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

/// Build a navmesh with two triangles sharing edge (1,2):
///   poly 0: vertices (0,0,0), (1,0,0), (0,0,1)
///   poly 1: vertices (1,0,0), (1,0,1), (0,0,1)
fn two_triangle_mesh() -> NavMesh3D {
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(1.0, 0.0, 1.0),
    ];
    let polys = vec![
        make_triangle(
            [0, 1, 2],
            [NavMeshPolygon3D::SENTINEL, 1, NavMeshPolygon3D::SENTINEL],
            0,
        ),
        make_triangle(
            [1, 3, 2],
            [NavMeshPolygon3D::SENTINEL, NavMeshPolygon3D::SENTINEL, 0],
            0,
        ),
    ];
    let area_ids = vec![0u8, 0u8];
    let mut mesh = NavMesh3D::new(0);
    mesh.vertices = vertices;
    mesh.polygons = polys;
    mesh.area_ids = area_ids;
    mesh
}

#[test]
fn astar_on_two_polygon_grid() {
    let mesh = two_triangle_mesh();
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
fn astar_returns_self_when_start_equals_goal() {
    let mesh = two_triangle_mesh();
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
    assert_eq!(corridor.cost, 0.0);
}

#[test]
fn astar_skips_impassable_areas() {
    // Three triangles in a strip: 0 - 1 - 2. Mark middle as NotWalkable
    // (area cost 0). Path from 0 to 2 must be empty (no other route).
    let vertices = vec![
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(1.0, 0.0, 1.0),
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::new(2.0, 0.0, 1.0),
    ];
    let polys = vec![
        // 0: (0,0)-(1,0)-(0,1), connected to 1 via edge (1,0)-(0,1).
        make_triangle(
            [0, 1, 2],
            [NavMeshPolygon3D::SENTINEL, 1, NavMeshPolygon3D::SENTINEL],
            AREA_WALKABLE,
        ),
        // 1: (1,0)-(1,1)-(0,1), connected to 0 and 2.
        make_triangle(
            [1, 3, 2],
            [2, NavMeshPolygon3D::SENTINEL, 0],
            AREA_NOT_WALKABLE,
        ),
        // 2: (1,0)-(2,0)-(1,1), connected to 1.
        make_triangle(
            [1, 4, 3],
            [NavMeshPolygon3D::SENTINEL, NavMeshPolygon3D::SENTINEL, 1],
            AREA_WALKABLE,
        ),
    ];
    let area_ids = vec![AREA_WALKABLE, AREA_NOT_WALKABLE, AREA_WALKABLE];
    let mut mesh = NavMesh3D::new(0);
    mesh.vertices = vertices;
    mesh.polygons = polys;
    mesh.area_ids = area_ids;
    let costs = default_costs();

    let corridor = find_corridor(&mesh, &costs, 0, Vec3::ZERO, 2, Vec3::new(1.5, 0.0, 0.5));
    assert!(
        corridor.polygons.is_empty(),
        "expected impassable strip to block path"
    );
}

#[test]
fn astar_returns_empty_for_unreachable() {
    // Two disconnected polygons.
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
            0,
        ),
        make_triangle(
            [3, 4, 5],
            [
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
                NavMeshPolygon3D::SENTINEL,
            ],
            0,
        ),
    ];
    let area_ids = vec![0u8, 0u8];
    let mut mesh = NavMesh3D::new(0);
    mesh.vertices = vertices;
    mesh.polygons = polys;
    mesh.area_ids = area_ids;
    let costs = default_costs();
    let corridor = find_corridor(&mesh, &costs, 0, Vec3::ZERO, 1, Vec3::new(10.5, 0.0, 10.5));
    assert!(corridor.polygons.is_empty());
}
