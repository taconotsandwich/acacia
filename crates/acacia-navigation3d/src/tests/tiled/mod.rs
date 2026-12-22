use acacia_core::Aabb3D;
use acacia_navigation::area::{AREA_JUMP, AREA_NOT_WALKABLE, AREA_WALKABLE, MAX_AREAS};
use glam::Vec3;

use crate::serialize::NavMeshDeserializeError;

use super::TileCoord;
use super::format::{NavMeshTile, TILED_NAVIGATION_VERSION, TileDeserializeError, TilePortal, read_tile, write_tile};
use super::mesh::TiledNavMesh;
use super::query::TiledNavMeshQuery;
use acacia_navigation::agent_type::NavAgentTypeId;
use acacia_navigation::area::NavAreaId;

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
    let tiled = TiledNavMesh::new(10.0, NavAgentTypeId(0));
    assert_eq!(tiled.loaded_tile_count(), 0);
    assert!(tiled.bounds().is_none());
}

#[test]
fn load_unload_changes_query_set() {
    let tiled = TiledNavMesh::new(10.0, NavAgentTypeId(0));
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
    let tiled = TiledNavMesh::new(10.0, NavAgentTypeId(0));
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
    let tiled = TiledNavMesh::new(10.0, NavAgentTypeId(0));
    let coord = TileCoord::new(2, -1);
    let tile = NavMeshTile::empty(coord, (Vec3::new(20.0, 0.0, -10.0), Vec3::new(30.0, 1.0, 0.0)));
    let bytes = write_tile(&tile);
    let loaded_coord = tiled.load_tile_from_bytes(&bytes).expect("decode and load");
    assert_eq!(loaded_coord, coord);
    assert!(tiled.is_loaded(coord));
    assert_eq!(
        tiled.bounds(),
        Some(Aabb3D::new(Vec3::new(20.0, 0.0, -10.0), Vec3::new(30.0, 1.0, 0.0)))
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
    let z_major = TiledNavMesh::new(tile_size, NavAgentTypeId(0));
    for coord in [TileCoord::new(0, 15), TileCoord::new(1, 10), TileCoord::new(2, 12)] {
        let min = coord.world_origin(tile_size);
        let max = min + Vec3::new(tile_size, 0.0, tile_size);
        z_major.load_tile(coord, NavMeshTile::empty(coord, (min, max)));
    }
    let z_hits = z_major.query_tiles_in_aabb(Vec3::new(-1.0, -1.0, 95.0), Vec3::new(35.0, 1.0, 165.0));
    assert_eq!(
        z_hits,
        vec![TileCoord::new(1, 10), TileCoord::new(2, 12), TileCoord::new(0, 15)]
    );

    // X-major layout: verify leaves remain ordered by X when X span dominates.
    let x_major = TiledNavMesh::new(tile_size, NavAgentTypeId(0));
    for coord in [TileCoord::new(10, 2), TileCoord::new(11, 0), TileCoord::new(14, 1)] {
        let min = coord.world_origin(tile_size);
        let max = min + Vec3::new(tile_size, 0.0, tile_size);
        x_major.load_tile(coord, NavMeshTile::empty(coord, (min, max)));
    }
    let x_hits = x_major.query_tiles_in_aabb(Vec3::new(95.0, -1.0, -1.0), Vec3::new(155.0, 1.0, 35.0));
    assert_eq!(
        x_hits,
        vec![TileCoord::new(10, 2), TileCoord::new(11, 0), TileCoord::new(14, 1)]
    );
}

#[test]
fn tiled_query_area_cost_respects_bounds_and_overrides() {
    let tiled = std::sync::Arc::new(TiledNavMesh::new(10.0, NavAgentTypeId(0)));
    let mut query = TiledNavMeshQuery::new(tiled);

    assert_eq!(query.area_cost(NavAreaId(AREA_WALKABLE)), 1.0);
    assert_eq!(query.area_cost(NavAreaId(AREA_NOT_WALKABLE)), 0.0);
    assert_eq!(query.area_cost(NavAreaId(AREA_JUMP)), 2.0);

    let last_valid = (MAX_AREAS - 1) as u8;
    query.set_area_cost(NavAreaId(5), 3.5);
    query.set_area_cost(NavAreaId(last_valid), 4.25);
    assert_eq!(query.area_cost(NavAreaId(5)), 3.5);
    assert_eq!(query.area_cost(NavAreaId(last_valid)), 4.25);

    assert_eq!(query.area_cost(NavAreaId(MAX_AREAS as u8)), 0.0);
    assert_eq!(query.area_cost(NavAreaId(200)), 0.0);
}
