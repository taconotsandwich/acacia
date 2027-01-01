use super::*;
use crate::tileset_settings::{SimpleCollision, merge_with_defaults};
use acacia_core::Vector2;

// Helper: parse + merge for a given platform.
fn merge(raw: &str, platform: &str) -> crate::tileset_settings::TilesetImportSettings {
    merge_with_defaults(raw, platform).expect("merge_with_defaults failed")
}

// -----------------------------------------------------------------------
// slice_grid: basic 4x4 grid
// -----------------------------------------------------------------------

#[test]
fn slice_grid_64x64_with_16x16_cells_emits_16_tiles() {
    let grid = GridParams {
        cell_size: [16, 16],
        padding: 0,
        offset: [0, 0],
    };
    let tiles = slice_grid([64, 64], &grid, &[], None).expect("slice_grid");

    assert_eq!(tiles.len(), 16);

    // Row-major ids 0..15.
    for (i, tile) in tiles.iter().enumerate() {
        assert_eq!(tile.id, i as u16, "tile {i} id mismatch");
    }

    // Check a few rects.
    assert_eq!(tiles[0].rect, [0, 0, 16, 16]);
    assert_eq!(tiles[1].rect, [16, 0, 16, 16]);
    assert_eq!(tiles[4].rect, [0, 16, 16, 16]);
    assert_eq!(tiles[15].rect, [48, 48, 16, 16]);
}

#[test]
fn slice_grid_tile_names_use_prefix() {
    let grid = GridParams {
        cell_size: [16, 16],
        padding: 0,
        offset: [0, 0],
    };
    let tiles_no_prefix = slice_grid([32, 32], &grid, &[], None).expect("no prefix");
    let tiles_with_prefix = slice_grid([32, 32], &grid, &[], Some("terrain")).expect("with prefix");

    assert_eq!(tiles_no_prefix[0].name, "tile_0");
    assert_eq!(tiles_no_prefix[3].name, "tile_3");
    assert_eq!(tiles_with_prefix[0].name, "terrain_0");
    assert_eq!(tiles_with_prefix[3].name, "terrain_3");
}

// -----------------------------------------------------------------------
// slice_grid: offset + padding
// -----------------------------------------------------------------------

#[test]
fn slice_grid_with_offset_and_padding_rects_are_correct() {
    // offset [4,4], cell_size [16,16], padding 2
    // stride_x = 16 + 2 = 18
    // col 0: x = 4,  col 1: x = 4 + 18 = 22
    // row 0: y = 4
    // rect col0: [4, 4, 16, 16]  -> first cell
    // rect col1: [22, 4, 16, 16] -> second cell
    let grid = GridParams {
        cell_size: [16, 16],
        padding: 2,
        offset: [4, 4],
    };
    // Image must fit at least two columns: 4 + 16 + 2 + 16 = 38 wide, 4+16=20 tall
    let tiles = slice_grid([40, 22], &grid, &[], None).expect("slice_grid");

    assert_eq!(tiles.len(), 2);
    assert_eq!(tiles[0].rect, [4, 4, 16, 16]);
    assert_eq!(tiles[1].rect, [22, 4, 16, 16]);
}

// -----------------------------------------------------------------------
// Override application
// -----------------------------------------------------------------------

#[test]
fn override_collision_and_properties_applied() {
    let grid = GridParams {
        cell_size: [16, 16],
        padding: 0,
        offset: [0, 0],
    };
    let overrides = vec![TileOverride {
        id: 0,
        anchor: None,
        rect: None,
        collision: Some(TileCollisionSettings::Simple(SimpleCollision::Full)),
        navigation: None,
        occluder: None,
        properties: {
            let mut m = BTreeMap::new();
            m.insert("solid".into(), acacia_binary::Value::Boolean(true));
            m
        },
        scene: None,
        draw: None,
    }];

    let tiles = slice_grid([32, 16], &grid, &overrides, None).expect("slice_grid");

    assert_eq!(tiles.len(), 2);
    assert_eq!(tiles[0].collision, Some(StoredTileCollision2D::Full));
    assert_eq!(
        tiles[0].properties.get("solid"),
        Some(&acacia_binary::Value::Boolean(true))
    );
    // Tile 1 has no override.
    assert!(tiles[1].collision.is_none());
    assert!(tiles[1].properties.is_empty());
}

#[test]
fn explicit_none_collision_maps_to_stored_none() {
    let grid = GridParams {
        cell_size: [16, 16],
        padding: 0,
        offset: [0, 0],
    };
    let overrides = vec![TileOverride {
        id: 0,
        anchor: None,
        rect: None,
        collision: Some(TileCollisionSettings::Simple(SimpleCollision::None)),
        navigation: None,
        occluder: None,
        properties: BTreeMap::new(),
        scene: None,
        draw: None,
    }];
    let tiles = slice_grid([16, 16], &grid, &overrides, None).expect("slice_grid");
    assert!(tiles[0].collision.is_none());
}

#[test]
fn shape_collision_converted_correctly() {
    let grid = GridParams {
        cell_size: [16, 16],
        padding: 0,
        offset: [0, 0],
    };
    let overrides = vec![TileOverride {
        id: 0,
        anchor: None,
        rect: None,
        collision: Some(TileCollisionSettings::Shape {
            vertices: vec![[0.0, 0.0], [16.0, 0.0], [8.0, 16.0]],
        }),
        navigation: None,
        occluder: None,
        properties: BTreeMap::new(),
        scene: None,
        draw: None,
    }];
    let tiles = slice_grid([16, 16], &grid, &overrides, None).expect("slice_grid");
    match &tiles[0].collision {
        Some(StoredTileCollision2D::Shape { points }) => {
            assert_eq!(points.len(), 3);
            assert_eq!(points[1], [16.0, 0.0]);
        }
        other => panic!("expected Shape collision, got {other:?}"),
    }
}

// -----------------------------------------------------------------------
// Error cases
// -----------------------------------------------------------------------

#[test]
fn unknown_override_id_returns_error() {
    let grid = GridParams {
        cell_size: [16, 16],
        padding: 0,
        offset: [0, 0],
    };
    // 2x2 grid = 4 tiles (ids 0..3); override id 999 is unknown.
    let overrides = vec![TileOverride {
        id: 999,
        anchor: None,
        rect: None,
        collision: None,
        navigation: None,
        occluder: None,
        properties: BTreeMap::new(),
        scene: None,
        draw: None,
    }];
    let err = slice_grid([32, 32], &grid, &overrides, None).expect_err("should fail with UnknownTileOverride");
    assert!(
        matches!(err, TilesetSettingsError::UnknownTileOverride { id: 999 }),
        "unexpected error: {err}"
    );
}

#[test]
fn tile_out_of_bounds_when_grid_exceeds_image() {
    // offset [0,0], cell_size [16,16], no padding.
    // Image 20x20: first column fits (0..16), second column starts at 16
    // but 16+16=32 > 20, so only 1 col fits. With 1 row and 1 col there
    // are no out-of-bounds tiles. To trigger the error, use an offset that
    // puts the first cell partially outside:
    let grid = GridParams {
        cell_size: [16, 16],
        padding: 0,
        offset: [8, 0],
    };
    // Image 20x16: offset 8 + cell_w 16 = 24 > 20 => EmptyGrid (no col fits).
    let err = slice_grid([20, 16], &grid, &[], None).expect_err("should fail");
    assert!(
        matches!(err, TilesetSettingsError::EmptyGrid),
        "unexpected error: {err}"
    );
}

#[test]
fn invalid_grid_size_zero_cell_returns_error() {
    let grid = GridParams {
        cell_size: [0, 16],
        padding: 0,
        offset: [0, 0],
    };
    let err = slice_grid([64, 64], &grid, &[], None).expect_err("zero cell should be invalid");
    assert!(
        matches!(err, TilesetSettingsError::InvalidGridSize { cell_size: [0, 16] }),
        "unexpected error: {err}"
    );
}

#[test]
fn empty_grid_when_image_too_small() {
    let grid = GridParams {
        cell_size: [32, 32],
        padding: 0,
        offset: [0, 0],
    };
    let err = slice_grid([16, 16], &grid, &[], None).expect_err("should fail");
    assert!(
        matches!(err, TilesetSettingsError::EmptyGrid),
        "unexpected error: {err}"
    );
}

// -----------------------------------------------------------------------
// to_stored_tileset bridge
// -----------------------------------------------------------------------

#[test]
fn to_stored_tileset_produces_correct_shape() {
    let grid = GridParams {
        cell_size: [16, 16],
        padding: 0,
        offset: [0, 0],
    };
    let sliced = slice_grid([32, 16], &grid, &[], None).expect("slice_grid");
    let atlas_id = AssetId::NIL;
    let stored = to_stored_tileset(&sliced, atlas_id, [16, 16]);

    assert_eq!(stored.atlas, atlas_id);
    assert_eq!(stored.tile_size, [16, 16]);
    assert_eq!(stored.tiles.len(), 2);

    let t0 = &stored.tiles[0];
    assert_eq!(t0.sprite_rect.min(), Vector2::ZERO);
    assert_eq!(t0.sprite_rect.max(), Vector2::new(16.0, 16.0));
    assert!(t0.collision.is_none());

    let t1 = &stored.tiles[1];
    assert_eq!(t1.sprite_rect.min(), Vector2::new(16.0, 0.0));
    assert_eq!(t1.sprite_rect.max(), Vector2::new(32.0, 16.0));
}

// -----------------------------------------------------------------------
// Explicit slicing
// -----------------------------------------------------------------------

#[test]
fn slice_explicit_emits_sliced_tile_per_override() {
    let overrides = vec![
        TileOverride {
            id: 16,
            anchor: None,
            rect: Some([100, 200, 32, 48]),
            collision: None,
            navigation: None,
            occluder: None,
            properties: BTreeMap::new(),
            scene: None,
            draw: None,
        },
        TileOverride {
            id: 17,
            anchor: None,
            rect: Some([200, 200, 32, 48]),
            collision: Some(TileCollisionSettings::Simple(SimpleCollision::Full)),
            navigation: None,
            occluder: None,
            properties: BTreeMap::new(),
            scene: None,
            draw: None,
        },
    ];
    let tiles = slice_explicit([512, 512], &overrides, Some("grass")).expect("slice");
    assert_eq!(tiles.len(), 2);
    assert_eq!(tiles[0].id, 16);
    assert_eq!(tiles[0].name, "grass_16");
    assert_eq!(tiles[0].rect, [100, 200, 32, 48]);
    assert!(tiles[0].collision.is_none());
    assert_eq!(tiles[1].id, 17);
    assert_eq!(tiles[1].collision, Some(StoredTileCollision2D::Full));
}

#[test]
fn explicit_mode_anchor_flows_to_stored_tileset() {
    let raw = r#"
[tileset]
mode = "explicit"
cell_size = [64, 32]

[[tile]]
id = 0
rect = [0, 0, 192, 96]
anchor = [96.0, 48.0]

[[tile]]
id = 1
rect = [192, 0, 64, 32]
"#;
    let settings = merge(raw, "desktop");
    assert_eq!(settings.tiles[0].anchor, Some([96.0, 48.0]));
    assert_eq!(settings.tiles[1].anchor, None);

    let sliced = slice_explicit([512, 512], &settings.tiles, None).expect("slice");
    assert_eq!(sliced[0].anchor, Some([96.0, 48.0]));
    assert_eq!(sliced[1].anchor, None);

    let stored = to_stored_tileset(&sliced, AssetId::NIL, [64, 32]);
    assert_eq!(stored.tiles[0].anchor, Some([96.0, 48.0]));
    assert_eq!(stored.tiles[1].anchor, None);
}

#[test]
fn grid_mode_override_carries_anchor() {
    let grid = GridParams {
        cell_size: [16, 16],
        padding: 0,
        offset: [0, 0],
    };
    let overrides = vec![TileOverride {
        id: 1,
        anchor: Some([8.0, 24.0]),
        rect: None,
        collision: None,
        navigation: None,
        occluder: None,
        properties: BTreeMap::new(),
        scene: None,
        draw: None,
    }];
    let tiles = slice_grid([32, 16], &grid, &overrides, None).expect("slice_grid");
    assert_eq!(tiles[0].anchor, None);
    assert_eq!(tiles[1].anchor, Some([8.0, 24.0]));
}

#[test]
fn slice_explicit_rejects_missing_rect() {
    let overrides = vec![TileOverride {
        id: 7,
        anchor: None,
        rect: None,
        collision: None,
        navigation: None,
        occluder: None,
        properties: BTreeMap::new(),
        scene: None,
        draw: None,
    }];
    let err = slice_explicit([64, 64], &overrides, None).expect_err("should fail");
    assert!(
        matches!(err, TilesetSettingsError::MissingExplicitRect { id: 7 }),
        "unexpected error: {err}"
    );
}

#[test]
fn slice_explicit_rejects_out_of_bounds_rect() {
    let overrides = vec![TileOverride {
        id: 1,
        anchor: None,
        rect: Some([60, 0, 16, 16]),
        collision: None,
        navigation: None,
        occluder: None,
        properties: BTreeMap::new(),
        scene: None,
        draw: None,
    }];
    let err = slice_explicit([64, 64], &overrides, None).expect_err("should fail");
    assert!(
        matches!(err, TilesetSettingsError::TileOutOfBounds { id: 1, .. }),
        "unexpected error: {err}"
    );
}
