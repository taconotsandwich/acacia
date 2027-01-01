use acacia_core::engine::ToGlam;
use acacia_core::{Aabb3D, Vector3};
use acacia_navigation::area::{AREA_WALKABLE, MAX_AREAS};
use glam::Vec3;

use crate::nav_mesh::{NavMesh3D, NavMeshPolygon3D};
use crate::serialize::NavMeshDeserializeError;

use super::TileCoord;
use super::format::{
    NavMeshTile, PORTAL_EDGE_EPS, TILED_NAVIGATION_VERSION, TileDeserializeError, TilePortal, read_tile, write_tile,
};
use super::mesh::TiledNavMesh;
use super::query::TiledNavMeshQuery;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;
use acacia_navigation::area_costs::AreaCostError;

#[test]
fn tile_coord_floor_semantics_negative() {
    let c = TileCoord::from_world(-0.1, -0.1, 10.0);
    assert_eq!(c, TileCoord::new(-1, -1));
}

#[test]
fn tile_coord_origin() {
    let c = TileCoord::from_world(15.0, 25.0, 10.0);
    assert_eq!(c, TileCoord::new(1, 2));
}

#[test]
fn empty_tiled_nav_mesh_has_no_loaded_tiles() {
    let tiled = TiledNavMesh::new(10.0, NavAgentTypeId::new(0));
    assert_eq!(tiled.loaded_tile_count(), 0);
    assert!(tiled.bounds().is_none());
}

#[test]
fn load_unload_changes_query_set() {
    let tiled = TiledNavMesh::new(10.0, NavAgentTypeId::new(0));
    let coord = TileCoord::new(0, 0);
    let tile = NavMeshTile::empty(coord, (Vec3::ZERO, Vec3::new(10.0, 0.0, 10.0)));
    tiled.load_tile(coord, tile);
    assert!(tiled.is_loaded(coord));
    assert_eq!(tiled.loaded_tile_count(), 1);
    assert!(tiled.unload_tile(coord));
    assert!(!tiled.is_loaded(coord));
}

#[test]
fn load_and_unload_advance_generation() {
    let tiled = TiledNavMesh::new(10.0, NavAgentTypeId::new(0));
    let gen0 = tiled.generation();
    assert!(gen0 >= 1, "fresh TiledNavMesh starts with generation >= 1");
    let coord = TileCoord::new(0, 0);
    let tile = NavMeshTile::empty(coord, (Vec3::ZERO, Vec3::new(10.0, 0.0, 10.0)));
    tiled.load_tile(coord, tile);
    let gen1 = tiled.generation();
    assert!(gen1 > gen0, "load_tile must bump the generation");
    assert!(tiled.unload_tile(coord));
    let gen2 = tiled.generation();
    assert!(gen2 > gen1, "unload_tile must bump the generation");
    // Unloading a missing tile leaves the generation unchanged.
    assert!(!tiled.unload_tile(TileCoord::new(99, 99)));
    assert_eq!(
        tiled.generation(),
        gen2,
        "unload of an unloaded tile must NOT bump the generation"
    );
}

#[test]
fn load_tile_from_bytes_decodes_and_loads_tile() {
    let tiled = TiledNavMesh::new(10.0, NavAgentTypeId::new(0));
    let coord = TileCoord::new(2, -1);
    let tile = NavMeshTile::empty(coord, (Vec3::new(20.0, 0.0, -10.0), Vec3::new(30.0, 1.0, 0.0)));
    let bytes = write_tile(&tile);
    let loaded_coord = tiled.load_tile_from_bytes(&bytes).expect("decode and load");
    assert_eq!(loaded_coord, coord);
    assert!(tiled.is_loaded(coord));
    assert_eq!(
        tiled.bounds(),
        Some(Aabb3D::new(
            Vector3::new(20.0, 0.0, -10.0),
            Vector3::new(30.0, 1.0, 0.0)
        ))
    );
}

#[test]
fn write_then_read_tile_envelope_round_trips() {
    let mut tile = NavMeshTile::empty(TileCoord::new(1, -2), (Vec3::ZERO, Vec3::new(10.0, 0.0, 10.0)));
    tile.portals.push(TilePortal {
        from_poly: 7,
        to_tile: TileCoord::new(2, -2),
        edge_a: Vec3::new(10.0, 0.0, 3.0),
        edge_b: Vec3::new(10.0, 0.0, 4.0),
    });
    let bytes = write_tile(&tile);
    let decoded = read_tile(&bytes).expect("decode");
    assert_eq!(decoded.coord, tile.coord);
    assert_eq!(decoded.tile_aabb, tile.tile_aabb);
    assert_eq!(decoded.portals, tile.portals);
}

#[test]
fn read_tile_rejects_bad_magic() {
    let mut bytes = write_tile(&NavMeshTile::empty(TileCoord::new(0, 0), (Vec3::ZERO, Vec3::ZERO)));
    bytes[0] = b'X';
    let err = read_tile(&bytes).unwrap_err();
    assert_eq!(err, TileDeserializeError::BadMagic);
}

#[test]
fn read_tile_requires_supported_version_and_complete_coverage() {
    const UNSUPPORTED_VERSION: u32 = TILED_NAVIGATION_VERSION + 1;
    let tile = NavMeshTile::empty(TileCoord::new(0, 0), (Vec3::ZERO, Vec3::ZERO));
    let mut wrong_version = write_tile(&tile);
    wrong_version[4..8].copy_from_slice(&UNSUPPORTED_VERSION.to_le_bytes());
    assert_eq!(
        read_tile(&wrong_version).unwrap_err(),
        TileDeserializeError::UnsupportedVersion(UNSUPPORTED_VERSION)
    );

    let mut trailing = write_tile(&tile);
    trailing.push(0);
    assert_eq!(read_tile(&trailing).unwrap_err(), TileDeserializeError::TrailingData);
}

fn tile_envelope_with_mesh_payload(payload: &[u8]) -> Vec<u8> {
    let mut bytes = write_tile(&NavMeshTile::empty(TileCoord::new(0, 0), (Vec3::ZERO, Vec3::ZERO)));
    // Empty tile has 0 portals, so the 4-byte mesh length sits at bytes 44..48
    // right after magic, version, coord, tile_aabb, and portal_count.
    bytes.truncate(44);
    bytes.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    bytes.extend_from_slice(payload);
    bytes
}

#[test]
fn read_tile_rejects_short_or_header_truncated_embedded_mesh() {
    let short_payload = tile_envelope_with_mesh_payload(b"AN");
    assert_eq!(
        read_tile(&short_payload).unwrap_err(),
        TileDeserializeError::Mesh(NavMeshDeserializeError::BadMagic)
    );

    let magic_only_payload = tile_envelope_with_mesh_payload(b"ANAV");
    assert_eq!(
        read_tile(&magic_only_payload).unwrap_err(),
        TileDeserializeError::Mesh(NavMeshDeserializeError::TruncatedHeader)
    );
}

#[test]
fn query_tiles_in_aabb_orders_leaves_along_major_bvh_axis() {
    let tile_size = 10.0;

    // Z-major layout: BTreeMap yields (0, 15), (1, 10), (2, 12), which is out of
    // Z order and keeps Z span larger than X span on the right child too.
    let z_major = TiledNavMesh::new(tile_size, NavAgentTypeId::new(0));
    for coord in [TileCoord::new(0, 15), TileCoord::new(1, 10), TileCoord::new(2, 12)] {
        let min = coord.world_origin(tile_size);
        let max = min.to_glam() + Vec3::new(tile_size, 0.0, tile_size);
        z_major.load_tile(coord, NavMeshTile::empty(coord, (min.to_glam(), max)));
    }
    let z_hits = z_major.query_tiles_in_aabb(Vector3::new(-1.0, -1.0, 95.0), Vector3::new(35.0, 1.0, 165.0));
    assert_eq!(
        z_hits,
        vec![TileCoord::new(1, 10), TileCoord::new(2, 12), TileCoord::new(0, 15)]
    );

    // X-major layout: verify leaves remain ordered by X when X span dominates.
    let x_major = TiledNavMesh::new(tile_size, NavAgentTypeId::new(0));
    for coord in [TileCoord::new(10, 2), TileCoord::new(11, 0), TileCoord::new(14, 1)] {
        let min = coord.world_origin(tile_size);
        let max = min.to_glam() + Vec3::new(tile_size, 0.0, tile_size);
        x_major.load_tile(coord, NavMeshTile::empty(coord, (min.to_glam(), max)));
    }
    let x_hits = x_major.query_tiles_in_aabb(Vector3::new(95.0, -1.0, -1.0), Vector3::new(155.0, 1.0, 35.0));
    assert_eq!(
        x_hits,
        vec![TileCoord::new(10, 2), TileCoord::new(11, 0), TileCoord::new(14, 1)]
    );
}

#[test]
fn tiled_query_area_cost_respects_bounds_and_overrides() {
    let tiled = std::sync::Arc::new(TiledNavMesh::new(10.0, NavAgentTypeId::new(0)));
    let mut query = TiledNavMeshQuery::new(tiled);

    assert_eq!(query.area_cost(NavAreaId::WALKABLE), 1.0);
    assert_eq!(query.area_cost(NavAreaId::NOT_WALKABLE), 0.0);
    assert_eq!(query.area_cost(NavAreaId::JUMP), 2.0);

    let last_valid = (MAX_AREAS - 1) as u8;
    query.set_area_cost(NavAreaId::new(5).unwrap(), 3.5).unwrap();
    query.set_area_cost(NavAreaId::new(last_valid).unwrap(), 4.25).unwrap();
    assert_eq!(query.area_cost(NavAreaId::new(5).unwrap()), 3.5);
    assert_eq!(query.area_cost(NavAreaId::new(last_valid).unwrap()), 4.25);

    for cost in [-1.0, f32::NAN, f32::INFINITY] {
        assert_eq!(
            query.set_area_cost(NavAreaId::WALKABLE, cost),
            Err(AreaCostError::InvalidCost)
        );
    }
    assert_eq!(query.area_cost(NavAreaId::WALKABLE), 1.0);
}

/// A tile at `coord` whose polygons are the quads `[min_x, min_z, max_x,
/// max_z]` at height zero, in order, with `portals`.
fn quad_tile(coord: TileCoord, quads: &[[f32; 4]], portals: Vec<TilePortal>) -> NavMeshTile {
    let mut vertices = Vec::new();
    let mut polygons = Vec::new();
    for quad in quads {
        let first = vertices.len() as u32;
        vertices.extend([
            Vec3::new(quad[0], 0.0, quad[1]),
            Vec3::new(quad[2], 0.0, quad[1]),
            Vec3::new(quad[2], 0.0, quad[3]),
            Vec3::new(quad[0], 0.0, quad[3]),
        ]);
        let mut vertex_indices = [NavMeshPolygon3D::SENTINEL; 6];
        for (slot, index) in vertex_indices.iter_mut().zip(first..first + 4) {
            *slot = index;
        }
        polygons.push(NavMeshPolygon3D {
            vertex_indices,
            neighbors: [NavMeshPolygon3D::SENTINEL; 6],
            vertex_count: 4,
            area: AREA_WALKABLE,
        });
    }
    let areas = vec![AREA_WALKABLE; polygons.len()];
    let bvh = crate::bvh::NavBvh::build(&polygons, &vertices);
    let mut mesh = NavMesh3D::new(NavAgentTypeId::new(0));
    mesh.set_for_test(vertices, polygons, areas, bvh);
    NavMeshTile {
        mesh,
        coord,
        tile_aabb: (Vec3::ZERO, Vec3::ZERO),
        portals,
    }
}

fn portal(from_poly: u32, to_tile: TileCoord, edge_a: [f32; 3], edge_b: [f32; 3]) -> TilePortal {
    TilePortal {
        from_poly,
        to_tile,
        edge_a: Vec3::from(edge_a),
        edge_b: Vec3::from(edge_b),
    }
}

const WEST: TileCoord = TileCoord { x: 0, z: 0 };
const EAST: TileCoord = TileCoord { x: 1, z: 0 };
const NORTH: TileCoord = TileCoord { x: 0, z: 1 };

/// Two quads stacked along z, with a portal from each into `EAST` and one
/// from the upper into `NORTH`.
fn west_tile() -> NavMeshTile {
    quad_tile(
        WEST,
        &[[0.0, 0.0, 10.0, 5.0], [0.0, 5.0, 10.0, 10.0]],
        vec![
            portal(0, EAST, [10.0, 0.0, 0.0], [10.0, 0.0, 5.0]),
            portal(1, EAST, [10.0, 0.0, 5.0], [10.0, 0.0, 10.0]),
            portal(1, NORTH, [10.0, 0.0, 10.0], [0.0, 0.0, 10.0]),
        ],
    )
}

/// The quads across `WEST`'s east edge, the upper one first unless
/// `lower_first`, with a portal back from each.
fn east_tile(lower_first: bool) -> NavMeshTile {
    let lower = [10.0, 0.0, 20.0, 5.0];
    let upper = [10.0, 5.0, 20.0, 10.0];
    let (quads, lower_poly, upper_poly) = if lower_first {
        ([lower, upper], 0, 1)
    } else {
        ([upper, lower], 1, 0)
    };
    quad_tile(
        EAST,
        &quads,
        vec![
            portal(lower_poly, WEST, [10.0, 0.0, 5.0], [10.0, 0.0, 0.0]),
            portal(upper_poly, WEST, [10.0, 0.0, 10.0], [10.0, 0.0, 5.0]),
        ],
    )
}

fn north_tile() -> NavMeshTile {
    quad_tile(NORTH, &[[0.0, 10.0, 10.0, 20.0]], Vec::new())
}

fn portal_targets(tiled: &TiledNavMesh, coord: TileCoord) -> Option<Vec<Option<u32>>> {
    tiled
        .tile_with_portal_targets(coord)
        .map(|(_, targets)| targets.to_vec())
}

#[test]
fn portals_lead_to_the_polygon_across_them_whichever_tile_loads_first() {
    for west_first in [true, false] {
        let tiled = TiledNavMesh::new(10.0, NavAgentTypeId::new(0));
        if west_first {
            tiled.load_tile(WEST, west_tile());
            assert_eq!(portal_targets(&tiled, WEST), Some(vec![None, None, None]));
            tiled.load_tile(EAST, east_tile(false));
        } else {
            tiled.load_tile(EAST, east_tile(false));
            assert_eq!(portal_targets(&tiled, EAST), Some(vec![None, None]));
            tiled.load_tile(WEST, west_tile());
        }

        assert_eq!(portal_targets(&tiled, WEST), Some(vec![Some(1), Some(0), None]));
        assert_eq!(portal_targets(&tiled, EAST), Some(vec![Some(0), Some(1)]));
    }
}

#[test]
fn a_tile_loaded_over_another_moves_the_portals_into_it() {
    let tiled = TiledNavMesh::new(10.0, NavAgentTypeId::new(0));
    tiled.load_tile(WEST, west_tile());
    tiled.load_tile(NORTH, north_tile());
    tiled.load_tile(EAST, east_tile(false));
    assert_eq!(portal_targets(&tiled, WEST), Some(vec![Some(1), Some(0), Some(0)]));

    tiled.load_tile(EAST, east_tile(true));

    assert_eq!(portal_targets(&tiled, WEST), Some(vec![Some(0), Some(1), Some(0)]));
    assert_eq!(portal_targets(&tiled, EAST), Some(vec![Some(0), Some(1)]));
}

#[test]
fn an_unloaded_tile_takes_only_the_portals_into_it() {
    let tiled = TiledNavMesh::new(10.0, NavAgentTypeId::new(0));
    tiled.load_tile(WEST, west_tile());
    tiled.load_tile(NORTH, north_tile());
    tiled.load_tile(EAST, east_tile(false));

    assert!(tiled.unload_tile(EAST));

    assert_eq!(portal_targets(&tiled, WEST), Some(vec![None, None, Some(0)]));
    assert_eq!(portal_targets(&tiled, EAST), None);
    assert_eq!(portal_targets(&tiled, NORTH), Some(Vec::new()));
}

/// The target of a portal out of `WEST` with the given endpoints, into a
/// tile at `EAST` holding `quads`.
fn target_of(edge_a: [f32; 3], edge_b: [f32; 3], quads: &[[f32; 4]]) -> Option<u32> {
    let tiled = TiledNavMesh::new(10.0, NavAgentTypeId::new(0));
    tiled.load_tile(EAST, quad_tile(EAST, quads, Vec::new()));
    tiled.load_tile(
        WEST,
        quad_tile(WEST, &[[0.0, 0.0, 10.0, 10.0]], vec![portal(0, EAST, edge_a, edge_b)]),
    );
    portal_targets(&tiled, WEST).expect("the west tile is loaded")[0]
}

#[test]
fn a_portal_matches_an_edge_in_either_direction_within_the_edge_tolerance() {
    let east = [[30.0, 0.0, 40.0, 10.0], [10.0, 0.0, 20.0, 10.0]];
    let near = 0.5 * PORTAL_EDGE_EPS;
    let far = 2.0 * PORTAL_EDGE_EPS;

    assert_eq!(target_of([10.0, 0.0, 0.0], [10.0, 0.0, 10.0], &east), Some(1));
    assert_eq!(target_of([10.0, 0.0, 10.0], [10.0, 0.0, 0.0], &east), Some(1));
    assert_eq!(
        target_of([10.0 + near, -near, near], [10.0 - near, near, 10.0 - near], &east),
        Some(1)
    );
    for offset in [[far, 0.0, 0.0], [0.0, far, 0.0], [0.0, 0.0, far]] {
        let moved = |point: [f32; 3], sign: f32| {
            [
                point[0] + sign * offset[0],
                point[1] + sign * offset[1],
                point[2] + sign * offset[2],
            ]
        };
        for sign in [1.0, -1.0] {
            assert_eq!(
                target_of(moved([10.0, 0.0, 0.0], sign), [10.0, 0.0, 10.0], &east),
                None,
                "first endpoint moved by {offset:?} * {sign}"
            );
            assert_eq!(
                target_of([10.0, 0.0, 0.0], moved([10.0, 0.0, 10.0], sign), &east),
                None,
                "second endpoint moved by {offset:?} * {sign}"
            );
        }
    }
}

#[test]
fn a_portal_matches_no_edge_that_shares_one_endpoint_or_a_diagonal() {
    let east = [[10.0, 0.0, 20.0, 10.0]];

    assert_eq!(target_of([10.0, 0.0, 0.0], [10.0, 0.0, 5.0], &east), None);
    assert_eq!(target_of([10.0, 0.0, 0.0], [20.0, 0.0, 10.0], &east), None);
    assert_eq!(target_of([10.0, 0.0, 0.0], [10.0, 0.0, 0.0], &east), None);
}

#[test]
fn a_portal_takes_the_first_polygon_with_its_edge_and_skips_broken_ones() {
    let shared = [[10.0, 0.0, 20.0, 10.0], [10.0, 0.0, 20.0, 10.0]];
    assert_eq!(target_of([10.0, 0.0, 0.0], [10.0, 0.0, 10.0], &shared), Some(0));

    let mut east = quad_tile(EAST, &shared, Vec::new());
    let mut polygons = east.mesh.polygons().to_vec();
    polygons[0].vertex_indices[3] = 1000;
    let vertices = east.mesh.vertices().to_vec();
    let bvh = crate::bvh::NavBvh::build(&polygons[1..], &vertices);
    east.mesh.set_for_test(vertices, polygons, vec![AREA_WALKABLE; 2], bvh);
    let tiled = TiledNavMesh::new(10.0, NavAgentTypeId::new(0));
    tiled.load_tile(EAST, east);
    tiled.load_tile(
        WEST,
        quad_tile(
            WEST,
            &[[0.0, 0.0, 10.0, 10.0]],
            vec![portal(0, EAST, [10.0, 0.0, 0.0], [10.0, 0.0, 10.0])],
        ),
    );

    assert_eq!(portal_targets(&tiled, WEST), Some(vec![Some(1)]));
}
