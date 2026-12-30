use super::*;

fn set_with_terrains(mode: AutoTileMode, count: usize) -> StoredAutoTileSet {
    StoredAutoTileSet {
        name: "Terrain".into(),
        mode,
        terrains: (0..count)
            .map(|i| StoredAutoTileTerrain {
                name: format!("t{i}"),
                color: [0.25, 0.5, 0.75, 1.0],
            })
            .collect(),
        transforms: AutoTileTransforms::default(),
    }
}

fn tile_8(set: u32, terrain: Option<u8>, peering: [i16; 8]) -> StoredAutoTile {
    StoredAutoTile {
        set,
        terrain,
        peering: peering.to_vec(),
        above: None,
        below: None,
        weight: 1.0,
    }
}

#[test]
fn stored_auto_tile_set_and_tile_roundtrip_toml() {
    let set = StoredAutoTileSet {
        name: "Dungeon".into(),
        mode: AutoTileMode::CornersAndSides,
        terrains: vec![
            StoredAutoTileTerrain {
                name: "Wall".into(),
                color: [0.6, 0.6, 0.7, 1.0],
            },
            StoredAutoTileTerrain {
                name: "Floor".into(),
                color: [0.3, 0.25, 0.2, 1.0],
            },
        ],
        transforms: AutoTileTransforms {
            flip_horizontal: true,
            flip_vertical: false,
            rotate: true,
            prefer_untransformed: true,
        },
    };
    let encoded_set = toml::to_string(&set).unwrap();
    assert_eq!(toml::from_str::<StoredAutoTileSet>(&encoded_set).unwrap(), set);

    let tile = StoredAutoTile {
        set: 0,
        terrain: Some(0),
        peering: vec![0, -1, 1, -1, -1, -1, -1, -1],
        above: Some(0),
        below: Some(1),
        weight: 2.5,
    };
    let encoded_tile = toml::to_string(&tile).unwrap();
    assert_eq!(toml::from_str::<StoredAutoTile>(&encoded_tile).unwrap(), tile);
}

#[test]
fn stored_defaults_omit_empty_transforms_and_apply_unit_weight_and_white_color() {
    let set: StoredAutoTileSet = toml::from_str(
        r#"
name = "Simple"
mode = "sides"
[[terrains]]
name = "Wall"
"#,
    )
    .unwrap();
    assert_eq!(set.terrains[0].color, [1.0, 1.0, 1.0, 1.0]);
    assert!(set.transforms.is_default());
    assert!(!toml::to_string(&set).unwrap().contains("transforms"));

    let tile: StoredAutoTile = toml::from_str(
        r#"
set = 0
peering = [0, -1, 0, -1, -1, -1, -1, -1]
"#,
    )
    .unwrap();
    assert_eq!(tile.terrain, None);
    assert_eq!(tile.above, None);
    assert_eq!(tile.below, None);
    assert_eq!(tile.weight, 1.0);
}

#[test]
fn validation_accepts_valid_2d_and_3d_sets_including_hex_and_255_terrains() {
    let max_set = set_with_terrains(AutoTileMode::CornersAndSides, MAX_AUTO_TILE_TERRAINS);
    let t0 = tile_8(0, Some(254), [254, -1, 0, -1, -1, -1, -1, -1]);
    let (sets, tiles) = validate_stored_auto_tiles(&[max_set], [(0, Some(&t0))], false).unwrap();
    assert_eq!(sets[0].terrains.len(), MAX_AUTO_TILE_TERRAINS);
    assert_eq!(tiles[0].unwrap().peering[0], Some(254));
    assert_eq!(tiles[0].unwrap().peering[1], None);

    let hex_set = set_with_terrains(AutoTileMode::Corners, 2);
    let hex_tile = StoredAutoTile {
        set: 0,
        terrain: None,
        peering: vec![0, 1, -1, 0, 1, -1],
        above: Some(0),
        below: Some(1),
        weight: 0.5,
    };
    let (_, hex_tiles) = validate_stored_auto_tiles(&[hex_set], [(7, Some(&hex_tile))], true).unwrap();
    let parsed = hex_tiles[0].unwrap();
    assert_eq!(
        parsed.peering,
        [Some(0), Some(1), None, Some(0), Some(1), None, None, None]
    );
    assert_eq!(parsed.above, Some(0));
    assert_eq!(parsed.below, Some(1));
}

#[test]
fn validation_rejects_more_than_255_terrains_and_invalid_colors() {
    let too_many = set_with_terrains(AutoTileMode::Sides, MAX_AUTO_TILE_TERRAINS + 1);
    assert_eq!(
        validate_stored_auto_tiles(&[too_many], std::iter::empty(), false).unwrap_err(),
        AutoTileValidationError::TooManyTerrains {
            set: 0,
            count: MAX_AUTO_TILE_TERRAINS + 1,
        }
    );

    for bad_color in [[-0.1, 0.0, 0.0, 1.0], [1.1, 0.0, 0.0, 1.0], [f32::NAN, 0.0, 0.0, 1.0]] {
        let mut set = set_with_terrains(AutoTileMode::Sides, 1);
        set.terrains[0].color = bad_color;
        let err = validate_stored_auto_tiles(&[set], std::iter::empty(), false).unwrap_err();
        assert!(matches!(
            err,
            AutoTileValidationError::InvalidTerrainColor { set: 0, terrain: 0, .. }
        ));
    }
}

#[test]
fn validation_rejects_unused_peering_slots_and_vertical_peering_in_2d() {
    let sides_set = set_with_terrains(AutoTileMode::Sides, 1);
    let bad_sides = tile_8(0, Some(0), [0, -1, -1, -1, 0, -1, -1, -1]);
    assert_eq!(
        validate_stored_auto_tiles(&[sides_set], [(3, Some(&bad_sides))], false).unwrap_err(),
        AutoTileValidationError::UnusedPeeringSlot {
            tile_id: 3,
            set: 0,
            mode: AutoTileMode::Sides,
            slot: 4,
        }
    );

    let corners_set = set_with_terrains(AutoTileMode::Corners, 1);
    let bad_corners = tile_8(0, None, [0, -1, -1, -1, 0, 0, 0, 0]);
    assert_eq!(
        validate_stored_auto_tiles(&[corners_set], [(4, Some(&bad_corners))], false).unwrap_err(),
        AutoTileValidationError::UnusedPeeringSlot {
            tile_id: 4,
            set: 0,
            mode: AutoTileMode::Corners,
            slot: 0,
        }
    );

    let set_2d = set_with_terrains(AutoTileMode::Sides, 1);
    let mut with_above = tile_8(0, Some(0), [0, -1, -1, -1, -1, -1, -1, -1]);
    with_above.above = Some(0);
    assert_eq!(
        validate_stored_auto_tiles(std::slice::from_ref(&set_2d), [(5, Some(&with_above))], false).unwrap_err(),
        AutoTileValidationError::VerticalPeeringIn2D { tile_id: 5 }
    );

    let mut with_below = tile_8(0, Some(0), [0, -1, -1, -1, -1, -1, -1, -1]);
    with_below.below = Some(0);
    assert_eq!(
        validate_stored_auto_tiles(&[set_2d], [(6, Some(&with_below))], false).unwrap_err(),
        AutoTileValidationError::VerticalPeeringIn2D { tile_id: 6 }
    );
}

#[test]
fn validation_rejects_bad_indices_lengths_weights_and_mixed_sets() {
    let set = set_with_terrains(AutoTileMode::CornersAndSides, 2);

    let bad_set = tile_8(1, Some(0), [-1; 8]);
    assert_eq!(
        validate_stored_auto_tiles(std::slice::from_ref(&set), [(0, Some(&bad_set))], true).unwrap_err(),
        AutoTileValidationError::SetOutOfRange {
            tile_id: 0,
            set: 1,
            set_count: 1,
        }
    );

    let bad_center = tile_8(0, Some(2), [-1; 8]);
    assert_eq!(
        validate_stored_auto_tiles(std::slice::from_ref(&set), [(1, Some(&bad_center))], true).unwrap_err(),
        AutoTileValidationError::TerrainOutOfRange {
            tile_id: 1,
            set: 0,
            terrain: 2,
            terrain_count: 2,
        }
    );

    for bad_raw in [-2_i16, 2_i16, 300_i16] {
        let bad_peering = tile_8(0, Some(0), [bad_raw, -1, -1, -1, -1, -1, -1, -1]);
        assert_eq!(
            validate_stored_auto_tiles(std::slice::from_ref(&set), [(2, Some(&bad_peering))], true).unwrap_err(),
            AutoTileValidationError::PeeringTerrainOutOfRange {
                tile_id: 2,
                set: 0,
                slot: 0,
                value: bad_raw,
                terrain_count: 2,
            }
        );
    }

    let mut bad_above = tile_8(0, Some(0), [-1; 8]);
    bad_above.above = Some(2);
    assert_eq!(
        validate_stored_auto_tiles(std::slice::from_ref(&set), [(3, Some(&bad_above))], true).unwrap_err(),
        AutoTileValidationError::VerticalTerrainOutOfRange {
            tile_id: 3,
            set: 0,
            direction: "above",
            terrain: 2,
            terrain_count: 2,
        }
    );

    let mut bad_below = tile_8(0, Some(0), [-1; 8]);
    bad_below.below = Some(2);
    assert_eq!(
        validate_stored_auto_tiles(std::slice::from_ref(&set), [(4, Some(&bad_below))], true).unwrap_err(),
        AutoTileValidationError::VerticalTerrainOutOfRange {
            tile_id: 4,
            set: 0,
            direction: "below",
            terrain: 2,
            terrain_count: 2,
        }
    );

    for bad_weight in [0.0, -1.0, f32::NAN, f32::INFINITY] {
        let mut tile = tile_8(0, Some(0), [-1; 8]);
        tile.weight = bad_weight;
        let err = validate_stored_auto_tiles(std::slice::from_ref(&set), [(5, Some(&tile))], true).unwrap_err();
        assert!(matches!(err, AutoTileValidationError::InvalidWeight { tile_id: 5, .. }));
    }

    let bad_len = StoredAutoTile {
        set: 0,
        terrain: Some(0),
        peering: vec![-1; 4],
        above: None,
        below: None,
        weight: 1.0,
    };
    assert_eq!(
        validate_stored_auto_tiles(std::slice::from_ref(&set), [(6, Some(&bad_len))], true).unwrap_err(),
        AutoTileValidationError::InvalidPeeringLength { tile_id: 6, len: 4 }
    );

    let tile_4_sided = tile_8(0, Some(0), [-1; 8]);
    let tile_hex = StoredAutoTile {
        set: 0,
        terrain: Some(0),
        peering: vec![-1; 6],
        above: None,
        below: None,
        weight: 1.0,
    };
    assert_eq!(
        validate_stored_auto_tiles(
            std::slice::from_ref(&set),
            [(7, Some(&tile_4_sided)), (8, Some(&tile_hex))],
            true
        )
        .unwrap_err(),
        AutoTileValidationError::MixedPeeringLength {
            tile_id: 8,
            set: 0,
            expected: 8,
            actual: 6,
        }
    );

    let centered = tile_8(0, Some(0), [-1; 8]);
    let boundary = tile_8(0, None, [-1; 8]);
    let err = validate_stored_auto_tiles(
        std::slice::from_ref(&set),
        [(9, Some(&centered)), (10, Some(&boundary))],
        true,
    )
    .unwrap_err();
    assert_eq!(
        err,
        AutoTileValidationError::MixedCenterTerrain {
            set: 0,
            centered_tile_id: 9,
            boundary_tile_id: 10,
        }
    );
    let msg = err.to_string();
    assert!(
        msg.contains("set 0") && msg.contains("tile 9") && msg.contains("tile 10"),
        "{msg}"
    );

    let err_rev = validate_stored_auto_tiles(&[set], [(11, Some(&boundary)), (12, Some(&centered))], true).unwrap_err();
    assert_eq!(
        err_rev,
        AutoTileValidationError::MixedCenterTerrain {
            set: 0,
            centered_tile_id: 12,
            boundary_tile_id: 11,
        }
    );
}

#[test]
fn runtime_validation_enforces_2d_vertical_peering_and_terrain_bounds() {
    let set = AutoTileSet {
        name: "Walls".into(),
        mode: AutoTileMode::Sides,
        terrains: vec![AutoTileTerrain {
            name: "Wall".into(),
            color: Color::WHITE,
        }],
        transforms: AutoTileTransforms::default(),
    };
    let mut tile = AutoTile::empty(0);
    tile.terrain = Some(0);
    tile.peering[0] = Some(0);
    validate_runtime_auto_tiles(std::slice::from_ref(&set), [(0, Some(&tile))], false).unwrap();

    tile.above = Some(0);
    assert_eq!(
        validate_runtime_auto_tiles(std::slice::from_ref(&set), [(0, Some(&tile))], false).unwrap_err(),
        AutoTileValidationError::VerticalPeeringIn2D { tile_id: 0 }
    );
    validate_runtime_auto_tiles(std::slice::from_ref(&set), [(0, Some(&tile))], true).unwrap();

    tile.peering[6] = Some(0);
    assert_eq!(
        validate_runtime_auto_tiles(std::slice::from_ref(&set), [(0, Some(&tile))], true).unwrap_err(),
        AutoTileValidationError::UnusedPeeringSlot {
            tile_id: 0,
            set: 0,
            mode: AutoTileMode::Sides,
            slot: 6,
        }
    );
}

#[test]
fn auto_tile_ffi_error_table_matches_csharp_enum() {
    for &(variant, _name, code) in &AutoTileFfiError::ALL {
        assert_eq!(variant as u8, code);
    }

    assert_eq!(
        AutoTileFfiError::from_auto_tile_error(&AutoTileError::SetOutOfRange { set: 1, count: 0 }),
        AutoTileFfiError::SetOutOfRange
    );
    assert_eq!(
        AutoTileFfiError::from_auto_tile_error(&AutoTileError::TerrainOutOfRange {
            set: 0,
            terrain: 2,
            count: 1,
        }),
        AutoTileFfiError::TerrainOutOfRange
    );
    assert_eq!(
        AutoTileFfiError::from_auto_tile_error(&AutoTileError::NoTile { set: 0, terrain: 0 }),
        AutoTileFfiError::NoTile
    );
    assert_eq!(
        AutoTileFfiError::from_auto_tile_error(&AutoTileError::BoundsOverflow),
        AutoTileFfiError::BoundsOverflow
    );
    assert_eq!(
        AutoTileFfiError::from_auto_tile_error(&AutoTileError::BoundsAllocation),
        AutoTileFfiError::BoundsAllocation
    );

    let csharp_path =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dotnet/Acacia/Engine/Tilemap/AutoTileFfiError.cs");
    let source = std::fs::read_to_string(&csharp_path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", csharp_path.display()));
    let body = source
        .split_once('{')
        .and_then(|(_, rest)| rest.rsplit_once('}'))
        .expect("AutoTileFfiError.cs must contain an enum body")
        .0;
    let parsed: Vec<(String, u8)> = body
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("//"))
        .map(|line| {
            let trimmed = line.trim_end_matches(',').trim();
            let (name, value) = trimmed
                .split_once('=')
                .unwrap_or_else(|| panic!("expected `Name = Value` in `{trimmed}`"));
            let code = value
                .trim()
                .parse::<u8>()
                .unwrap_or_else(|e| panic!("invalid byte value in `{trimmed}`: {e}"));
            (name.trim().to_string(), code)
        })
        .collect();
    let expected: Vec<(String, u8)> = AutoTileFfiError::ALL
        .iter()
        .map(|&(_, name, code)| (name.to_string(), code))
        .collect();
    assert_eq!(parsed, expected);
}
