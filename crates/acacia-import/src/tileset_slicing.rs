//! Grid and explicit slicing algorithms for the `.tilesetimport` file format,
//! plus the bridge into `acacia_tilemap`'s stored representation.
//!
//! Mirrors `sprite_slicing`: takes the resolved settings from
//! [`crate::tileset_settings`] and turns them into [`SlicedTile`]s the
//! importer assembles into a [`acacia_tilemap::tileset::StoredTileset`].

use std::collections::BTreeMap;
use std::collections::HashMap;

use acacia_core::AssetId;
use acacia_render2d::Rect2;
use acacia_tilemap::tileset::{StoredTileCollision, StoredTileDef, StoredTileset};
use glam::Vec2;

use crate::tileset_settings::{
    GridParams, TileCollisionSettings, TileOverride, TilesetSettingsError,
};

// ---------------------------------------------------------------------------
// Sliced tile output
// ---------------------------------------------------------------------------

/// One tile produced by a slicing strategy, ready to be turned into a
/// `StoredTileDef`.
#[derive(Debug, Clone)]
pub struct SlicedTile {
    /// Row-major tile id: `row * cols + col`.
    pub id: u16,
    /// Generated or overridden tile name.
    pub name: String,
    /// Pixel rect within the source image: `[x, y, width, height]`.
    pub rect: [u32; 4],
    /// Anchor pixel from the rect's top-left (+Y down); `None` = centred.
    pub anchor: Option<[f32; 2]>,
    /// Resolved collision — `None` means no collision.
    pub collision: Option<StoredTileCollision>,
    /// Free-form properties forwarded verbatim.
    pub properties: BTreeMap<String, toml::Value>,
}

// ---------------------------------------------------------------------------
// Grid slicing
// ---------------------------------------------------------------------------

/// Walk a uniform grid over an image of `image_size`, apply per-tile
/// `overrides`, and return a `SlicedTile` for every grid cell.
///
/// # Tile id
///
/// Ids are row-major: `id = row * cols + col`, starting from `0`.
///
/// # Tile name
///
/// If `name_prefix` is `Some("terrain")` the name for tile 3 is `"terrain_3"`.
/// Otherwise it is `"tile_3"`.
///
/// # Errors
///
/// * [`TilesetSettingsError::InvalidGridSize`] — `cell_size` is zero on either axis.
/// * [`TilesetSettingsError::EmptyGrid`] — no cells fit within `image_size`.
/// * [`TilesetSettingsError::UnknownTileOverride`] — an override id has no
///   corresponding grid cell.
pub fn slice_grid(
    image_size: [u32; 2],
    grid: &GridParams,
    overrides: &[TileOverride],
    name_prefix: Option<&str>,
) -> Result<Vec<SlicedTile>, TilesetSettingsError> {
    let [img_w, img_h] = image_size;
    let [cell_w, cell_h] = grid.cell_size;

    if cell_w == 0 || cell_h == 0 {
        return Err(TilesetSettingsError::InvalidGridSize {
            cell_size: grid.cell_size,
        });
    }

    let stride_x = cell_w + grid.padding;
    let stride_y = cell_h + grid.padding;
    let [off_x, off_y] = grid.offset;

    // Count columns and rows that fit entirely within the image.
    let cols = if img_w >= off_x + cell_w {
        (img_w - off_x - cell_w) / stride_x + 1
    } else {
        0
    };
    let rows = if img_h >= off_y + cell_h {
        (img_h - off_y - cell_h) / stride_y + 1
    } else {
        0
    };

    if cols == 0 || rows == 0 {
        return Err(TilesetSettingsError::EmptyGrid);
    }

    let total = rows * cols;

    // Fast-fail: validate every override id maps to a real grid cell before
    // doing any work.
    for ov in overrides {
        if ov.id as u32 >= total {
            return Err(TilesetSettingsError::UnknownTileOverride { id: ov.id });
        }
    }

    // Build override lookup by tile id.
    let override_map: HashMap<u16, &TileOverride> = overrides.iter().map(|o| (o.id, o)).collect();

    let mut tiles: Vec<SlicedTile> = Vec::with_capacity(total as usize);

    for row in 0..rows {
        for col in 0..cols {
            let id = (row * cols + col) as u16;
            let x = off_x + col * stride_x;
            let y = off_y + row * stride_y;

            debug_assert!(
                x + cell_w <= img_w && y + cell_h <= img_h,
                "slice_grid invariant: cell ({x}, {y}, {cell_w}x{cell_h}) inside {img_w}x{img_h} — cols/rows math should preclude this",
            );

            let prefix = name_prefix.unwrap_or("tile");
            let name = format!("{prefix}_{id}");

            let (anchor, collision, properties) = if let Some(ov) = override_map.get(&id) {
                let col_stored = ov
                    .collision
                    .as_ref()
                    .and_then(TileCollisionSettings::to_stored);
                (ov.anchor, col_stored, ov.properties.clone())
            } else {
                (None, None, BTreeMap::new())
            };

            tiles.push(SlicedTile {
                id,
                name,
                rect: [x, y, cell_w, cell_h],
                anchor,
                collision,
                properties,
            });
        }
    }

    Ok(tiles)
}

// ---------------------------------------------------------------------------
// Explicit slicing
// ---------------------------------------------------------------------------

/// Build `SlicedTile`s directly from per-tile `[[tile]]` entries when the
/// caller specified `mode = "explicit"`. Every override must carry a `rect`;
/// the function returns [`TilesetSettingsError::MissingExplicitRect`] for
/// the first override that doesn't.
///
/// Tile ids are caller-chosen (not row-major), which matches how non-uniform
/// upstream tilesets number their tiles. Names follow the same prefix rule
/// as [`slice_grid`].
pub fn slice_explicit(
    image_size: [u32; 2],
    overrides: &[TileOverride],
    name_prefix: Option<&str>,
) -> Result<Vec<SlicedTile>, TilesetSettingsError> {
    let [img_w, img_h] = image_size;
    let mut tiles: Vec<SlicedTile> = Vec::with_capacity(overrides.len());
    for ov in overrides {
        let rect = ov
            .rect
            .ok_or(TilesetSettingsError::MissingExplicitRect { id: ov.id })?;
        let [x, y, w, h] = rect;
        if w == 0
            || h == 0
            || x.checked_add(w).map_or(true, |r| r > img_w)
            || y.checked_add(h).map_or(true, |b| b > img_h)
        {
            return Err(TilesetSettingsError::TileOutOfBounds { id: ov.id, rect });
        }

        let prefix = name_prefix.unwrap_or("tile");
        let name = format!("{prefix}_{}", ov.id);
        let collision = ov
            .collision
            .as_ref()
            .and_then(TileCollisionSettings::to_stored);
        tiles.push(SlicedTile {
            id: ov.id,
            name,
            rect,
            anchor: ov.anchor,
            collision,
            properties: ov.properties.clone(),
        });
    }
    if tiles.is_empty() {
        return Err(TilesetSettingsError::EmptyGrid);
    }
    Ok(tiles)
}

// ---------------------------------------------------------------------------
// Stored output bridge
// ---------------------------------------------------------------------------

/// Assemble a [`StoredTileset`] from a slice of [`SlicedTile`]s.
///
/// `atlas_id` is a placeholder supplied by the caller — commit #2 (the importer)
/// resolves the packed atlas `AssetId` and passes it here. `tile_size_px` must
/// match the `cell_size` used when slicing.
///
/// The `sprite_rect` on each `StoredTileDef` uses the tile's pixel-space
/// bounding box expressed as a [`Rect2`].
pub fn to_stored_tileset(
    sliced: &[SlicedTile],
    atlas_id: AssetId,
    tile_size_px: [u32; 2],
) -> StoredTileset {
    let tiles: Vec<StoredTileDef> = sliced
        .iter()
        .map(|t| {
            let [x, y, w, h] = t.rect;
            let sprite_rect = Rect2::new(
                Vec2::new(x as f32, y as f32),
                Vec2::new((x + w) as f32, (y + h) as f32),
            );
            StoredTileDef {
                sprite_rect,
                anchor: t.anchor,
                collision: t.collision.clone(),
                // BTreeMap -> HashMap is lossless. SlicedTile uses BTreeMap for
                // deterministic test output; StoredTileDef uses HashMap to match the
                // existing acacia-tilemap type.
                properties: t
                    .properties
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect(),
            }
        })
        .collect();

    StoredTileset {
        atlas: atlas_id,
        tile_size: tile_size_px,
        tiles,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tileset_settings::{merge_with_defaults, SimpleCollision};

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
        let tiles_with_prefix =
            slice_grid([32, 32], &grid, &[], Some("terrain")).expect("with prefix");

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
            properties: {
                let mut m = BTreeMap::new();
                m.insert("solid".into(), toml::Value::Boolean(true));
                m
            },
        }];

        let tiles = slice_grid([32, 16], &grid, &overrides, None).expect("slice_grid");

        assert_eq!(tiles.len(), 2);
        assert_eq!(tiles[0].collision, Some(StoredTileCollision::Full));
        assert_eq!(
            tiles[0].properties.get("solid"),
            Some(&toml::Value::Boolean(true))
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
            properties: BTreeMap::new(),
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
            properties: BTreeMap::new(),
        }];
        let tiles = slice_grid([16, 16], &grid, &overrides, None).expect("slice_grid");
        match &tiles[0].collision {
            Some(StoredTileCollision::Shape { points }) => {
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
            properties: BTreeMap::new(),
        }];
        let err = slice_grid([32, 32], &grid, &overrides, None)
            .expect_err("should fail with UnknownTileOverride");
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
            matches!(
                err,
                TilesetSettingsError::InvalidGridSize { cell_size: [0, 16] }
            ),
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
        assert_eq!(t0.sprite_rect.min, Vec2::ZERO);
        assert_eq!(t0.sprite_rect.max, Vec2::new(16.0, 16.0));
        assert!(t0.collision.is_none());

        let t1 = &stored.tiles[1];
        assert_eq!(t1.sprite_rect.min, Vec2::new(16.0, 0.0));
        assert_eq!(t1.sprite_rect.max, Vec2::new(32.0, 16.0));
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
                properties: BTreeMap::new(),
            },
            TileOverride {
                id: 17,
                anchor: None,
                rect: Some([200, 200, 32, 48]),
                collision: Some(TileCollisionSettings::Simple(SimpleCollision::Full)),
                properties: BTreeMap::new(),
            },
        ];
        let tiles = slice_explicit([512, 512], &overrides, Some("grass")).expect("slice");
        assert_eq!(tiles.len(), 2);
        assert_eq!(tiles[0].id, 16);
        assert_eq!(tiles[0].name, "grass_16");
        assert_eq!(tiles[0].rect, [100, 200, 32, 48]);
        assert!(tiles[0].collision.is_none());
        assert_eq!(tiles[1].id, 17);
        assert_eq!(tiles[1].collision, Some(StoredTileCollision::Full));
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
            properties: BTreeMap::new(),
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
            properties: BTreeMap::new(),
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
            properties: BTreeMap::new(),
        }];
        let err = slice_explicit([64, 64], &overrides, None).expect_err("should fail");
        assert!(
            matches!(err, TilesetSettingsError::TileOutOfBounds { id: 1, .. }),
            "unexpected error: {err}"
        );
    }
}
