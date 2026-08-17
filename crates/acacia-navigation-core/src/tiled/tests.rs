#[cfg(test)]
mod tests {
    use super::*;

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
    fn empty_tiled_navmesh_has_no_loaded_tiles() {
        let tiled = TiledNavMesh3D::new(10.0, 0);
        assert_eq!(tiled.loaded_tile_count(), 0);
        assert!(tiled.bounds().is_none());
    }

    #[test]
    fn load_unload_changes_query_set() {
        let tiled = TiledNavMesh3D::new(10.0, 0);
        let coord = TileCoord::new(0, 0);
        let tile = NavMeshTile3D::empty(coord, (Vec3::ZERO, Vec3::new(10.0, 0.0, 10.0)));
        tiled.load_tile(coord, tile);
        assert!(tiled.is_loaded(coord));
        assert_eq!(tiled.loaded_tile_count(), 1);
        assert!(tiled.unload_tile(coord));
        assert!(!tiled.is_loaded(coord));
    }

    #[test]
    fn load_and_unload_advance_generation() {
        let tiled = TiledNavMesh3D::new(10.0, 0);
        let gen0 = tiled.generation();
        assert!(gen0 >= 1, "fresh TiledNavMesh3D starts with generation >= 1");
        let coord = TileCoord::new(0, 0);
        let tile = NavMeshTile3D::empty(coord, (Vec3::ZERO, Vec3::new(10.0, 0.0, 10.0)));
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
    fn write_then_read_tile_envelope_round_trips() {
        let mut tile = NavMeshTile3D::empty(
            TileCoord::new(1, -2),
            (Vec3::ZERO, Vec3::new(10.0, 0.0, 10.0)),
        );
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
        let mut bytes = write_tile(&NavMeshTile3D::empty(
            TileCoord::new(0, 0),
            (Vec3::ZERO, Vec3::ZERO),
        ));
        bytes[0] = b'X';
        let err = read_tile(&bytes).unwrap_err();
        assert_eq!(err, TileDeserializeError::BadMagic);
    }

    #[test]
    fn read_tile_requires_supported_version_and_complete_coverage() {
        const UNSUPPORTED_VERSION: u32 = u32::MAX;
        let tile = NavMeshTile3D::empty(TileCoord::new(0, 0), (Vec3::ZERO, Vec3::ZERO));
        let mut wrong_version = write_tile(&tile);
        wrong_version[4..8].copy_from_slice(&UNSUPPORTED_VERSION.to_le_bytes());
        assert_eq!(
            read_tile(&wrong_version).unwrap_err(),
            TileDeserializeError::UnsupportedVersion(UNSUPPORTED_VERSION)
        );

        let mut trailing = write_tile(&tile);
        trailing.push(0);
        assert_eq!(
            read_tile(&trailing).unwrap_err(),
            TileDeserializeError::TrailingData
        );
    }
}
