//! Grid and explicit slicing algorithms for the `.tilesetimport` file format,
//! plus the bridge into `acacia_tilemap`'s stored representation.
//!
//! Mirrors `sprite_slicing`: takes the resolved settings from
//! [`crate::tileset_settings`] and turns them into [`SlicedTile`]s the
//! importer assembles into a [`acacia_tilemap::tileset::StoredTileset2D`].

use std::collections::BTreeMap;
use std::collections::HashMap;

use acacia_core::AssetId;
use acacia_tilemap::tileset::{
    StoredTileCollision2D, StoredTileDef2D, StoredTileNavigation2D, StoredTileOccluder2D, StoredTileset2D,
};
use glam::Vec2;

use crate::tileset_settings::{
    GridParams, TileCollisionSettings, TileNavigationSettings, TileOccluderSettings, TileOverride, TilesetSettingsError,
};

// ---------------------------------------------------------------------------
// Sliced tile output
// ---------------------------------------------------------------------------

/// One tile produced by a slicing strategy, ready to be turned into a
/// `StoredTileDef2D`.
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
    pub collision: Option<StoredTileCollision2D>,
    pub navigation: Option<StoredTileNavigation2D>,
    pub occluder: Option<StoredTileOccluder2D>,
    /// Free-form properties forwarded verbatim.
    pub properties: BTreeMap<String, acacia_binary::Value>,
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

            let (anchor, collision, navigation, occluder, properties) = if let Some(ov) = override_map.get(&id) {
                let col_stored = ov.collision.as_ref().and_then(TileCollisionSettings::to_stored);
                let navigation = ov.navigation.as_ref().and_then(TileNavigationSettings::to_stored);
                let occluder = ov.occluder.as_ref().and_then(TileOccluderSettings::to_stored);
                (ov.anchor, col_stored, navigation, occluder, ov.properties.clone())
            } else {
                (None, None, None, None, BTreeMap::new())
            };

            tiles.push(SlicedTile {
                id,
                name,
                rect: [x, y, cell_w, cell_h],
                anchor,
                collision,
                navigation,
                occluder,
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
        let rect = ov.rect.ok_or(TilesetSettingsError::MissingExplicitRect { id: ov.id })?;
        let [x, y, w, h] = rect;
        if w == 0 || h == 0 || x.checked_add(w).is_none_or(|r| r > img_w) || y.checked_add(h).is_none_or(|b| b > img_h)
        {
            return Err(TilesetSettingsError::TileOutOfBounds { id: ov.id, rect });
        }

        let prefix = name_prefix.unwrap_or("tile");
        let name = format!("{prefix}_{}", ov.id);
        let collision = ov.collision.as_ref().and_then(TileCollisionSettings::to_stored);
        tiles.push(SlicedTile {
            id: ov.id,
            name,
            rect,
            anchor: ov.anchor,
            collision,
            navigation: ov.navigation.as_ref().and_then(TileNavigationSettings::to_stored),
            occluder: ov.occluder.as_ref().and_then(TileOccluderSettings::to_stored),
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

/// Assemble a [`StoredTileset2D`] from a slice of [`SlicedTile`]s without a
/// companion normal map.
pub fn to_stored_tileset(sliced: &[SlicedTile], atlas_id: AssetId, tile_size_px: [u32; 2]) -> StoredTileset2D {
    to_stored_tileset_with_normal(sliced, atlas_id, None, tile_size_px)
}

/// Assemble a [`StoredTileset2D`] from a slice of [`SlicedTile`]s with an
/// optional companion normal-map texture asset id.
pub fn to_stored_tileset_with_normal(
    sliced: &[SlicedTile],
    atlas_id: AssetId,
    normal_atlas: Option<AssetId>,
    tile_size_px: [u32; 2],
) -> StoredTileset2D {
    let tiles: Vec<StoredTileDef2D> = sliced
        .iter()
        .map(|t| {
            let [x, y, w, h] = t.rect;
            let sprite_rect = acacia_core::engine::rect_between(
                Vec2::new(x as f32, y as f32),
                Vec2::new((x + w) as f32, (y + h) as f32),
            );
            StoredTileDef2D {
                sprite_rect,
                anchor: t.anchor,
                collision: t.collision.clone(),
                navigation: t.navigation.clone(),
                occluder: t.occluder.clone(),
                // BTreeMap -> HashMap is lossless. SlicedTile uses BTreeMap for
                // deterministic test output; StoredTileDef2D uses HashMap to match the
                // existing acacia-tilemap type.
                properties: t.properties.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
                animation: Vec::new(),
                auto_tile: None,
                scene: None,
                draw: true,
            }
        })
        .collect();

    StoredTileset2D {
        atlas: atlas_id,
        normal_atlas,
        tile_size: tile_size_px,
        tiles,
        auto_tile_sets: Vec::new(),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/tileset_slicing/mod.rs"]
mod tests;
