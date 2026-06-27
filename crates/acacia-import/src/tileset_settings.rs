//! Sidecar TOML schema, layered merging, and grid slicing for the
//! `.tilesetimport` file format.
//!
//! # Design: dependency on `acacia-tilemap`
//!
//! `acacia-import` can safely depend on `acacia-tilemap` because `acacia-tilemap`
//! does not (transitively) depend on `acacia-import`. Adding the path dependency
//! in `Cargo.toml` creates no cycle.  Because there is no cycle risk, the bridge
//! function [`to_stored_tileset`] uses `acacia_tilemap::StoredTileset`,
//! `StoredTileDef`, and `StoredTileCollision` directly rather than duplicating
//! those shapes here.  The atlas `AssetId` is a caller-supplied parameter; the
//! importer (commit #2) resolves the packed atlas handle and fills it in.
//!
//! # Layered merging
//!
//! Mirrors `sprite_settings`: every field on texture and tileset sub-structs is
//! `Option<T>` and defaults come from `#[serde(default)]`. The merge order is:
//!   built-in defaults → `[texture]` / `[tileset]` top-level → `[platform.<active>]`
//!
//! The highest layer that sets a field wins, exactly as in `SpriteImportSettings`.

use std::collections::BTreeMap;
use std::collections::HashMap;

use acacia_core::AssetId;
use acacia_render2d::Rect2;
use acacia_tilemap::tileset::{StoredTileCollision, StoredTileDef, StoredTileset};
use glam::Vec2;
use serde::Deserialize;
use thiserror::Error;

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

/// Errors produced by schema merging and grid slicing.
#[derive(Debug, Error)]
pub enum TilesetSettingsError {
    /// The raw TOML could not be deserialised.
    #[error("failed to parse tileset import settings: {0}")]
    TomlParse(#[from] toml::de::Error),

    /// A grid cell partially or fully exceeds the image bounds.
    ///
    /// Not returned by [`slice_grid`] (the cols/rows math guarantees every cell
    /// is in-bounds). Reserved for future slicing strategies such as
    /// `TiledJson`, which may produce arbitrary per-tile rects.
    #[error("tile {id} rect {rect:?} is out of image bounds")]
    TileOutOfBounds { id: u16, rect: [u32; 4] },

    /// An override specified an id that does not correspond to any grid cell.
    #[error("tile override id {id} does not correspond to any grid cell")]
    UnknownTileOverride { id: u16 },

    /// The `cell_size` field was zero on at least one axis.
    #[error("grid cell_size must be positive on both axes, got {cell_size:?}")]
    InvalidGridSize { cell_size: [u32; 2] },

    /// The grid produced zero tiles (image too small for even one cell).
    #[error("grid produced no tiles; image may be too small for the given cell_size and offset")]
    EmptyGrid,

    /// `mode = "explicit"` requires every `[[tile]]` entry to set `rect`.
    #[error("tile {id} is missing required `rect` in explicit mode")]
    MissingExplicitRect { id: u16 },
}

// ---------------------------------------------------------------------------
// Enums mirroring sprite_settings
// ---------------------------------------------------------------------------

/// Sampler filter mode (mirrors `acacia_render2d::SpriteFilter`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TilesetFilter {
    Nearest,
    Linear,
}

/// Sampler wrap mode (mirrors `acacia_render2d::SpriteWrap`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TilesetWrap {
    Clamp,
    Repeat,
    Mirror,
}

/// Colour-space classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TilesetColorSpace {
    Srgb,
    Linear,
}

// ---------------------------------------------------------------------------
// Collision settings (TOML-serialisable mirror of StoredTileCollision)
// ---------------------------------------------------------------------------

/// Per-tile collision setting expressed in the sidecar.
///
/// When the `[[tile]]` entry omits the `collision` field, the tile has no
/// collision (equivalent to `None` on `StoredTileDef::collision`).
///
/// The variant is chosen by structural shape (`untagged`): a string selects
/// `Simple`; a table with a `vertices` field selects `Shape`.
///
/// ```toml
/// [[tile]]
/// id = 0
/// collision = "full"
///
/// [[tile]]
/// id = 1
/// collision = { vertices = [[0.0, 0.0], [16.0, 8.0]] }
///
/// [[tile]]
/// id = 2
/// collision = "none"
/// ```
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum TileCollisionSettings {
    /// String shorthand: `"full"` or `"none"`.
    Simple(SimpleCollision),
    /// Inline shape table: `{ vertices = [...] }`.
    Shape { vertices: Vec<[f32; 2]> },
}

/// String shorthand values for `TileCollisionSettings`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SimpleCollision {
    /// Whole tile cell is solid.
    Full,
    /// Explicit no-collision.
    None,
}

impl TileCollisionSettings {
    /// Convert to the stored representation. Returns `None` for explicit `None`
    /// collision, which `StoredTileDef` stores as `collision: None`.
    pub fn to_stored(&self) -> Option<StoredTileCollision> {
        match self {
            TileCollisionSettings::Simple(SimpleCollision::Full) => Some(StoredTileCollision::Full),
            TileCollisionSettings::Simple(SimpleCollision::None) => None,
            TileCollisionSettings::Shape { vertices } => Some(StoredTileCollision::Shape {
                points: vertices.clone(),
            }),
        }
    }
}

// ---------------------------------------------------------------------------
// Slicing mode
// ---------------------------------------------------------------------------

/// Grid parameters extracted from `SlicingMode::Grid` for use by slicing logic.
#[derive(Debug, Clone, PartialEq)]
pub struct GridParams {
    /// Dimensions of each tile cell in pixels: `[width, height]`.
    pub cell_size: [u32; 2],
    /// Pixel gap between adjacent cells (both horizontal and vertical).
    pub padding: u32,
    /// Pixel offset from the top-left corner of the image to the first cell.
    pub offset: [u32; 2],
}

/// Slicing strategy for a tileset.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case", tag = "mode")]
pub enum SlicingMode {
    /// Uniform cell grid across the source image.
    Grid {
        /// Tile cell dimensions `[width, height]` in pixels. Required.
        cell_size: [u32; 2],
        /// Gap between cells in pixels. Defaults to `0`.
        #[serde(default)]
        padding: u32,
        /// Top-left pixel offset before the first cell. Defaults to `[0, 0]`.
        #[serde(default)]
        offset: [u32; 2],
    },
    /// Points at a sibling Tiled tileset metadata file (`.tsj` or `.tsx`).
    /// The actual parsing of that file lives in a later commit.
    TiledJson {
        /// Path to the Tiled tileset file, relative to the source image.
        source: String,
    },
    /// Per-tile arbitrary rects, supplied via the top-level `[[tile]]` array.
    /// Every entry must set `rect = [x, y, w, h]`. Used by importers fed from
    /// non-uniform sources (e.g. tilesets with irregular cell sizes or
    /// pre-composited multi-atlas packs).
    Explicit {
        /// Logical grid-cell dimensions `[width, height]` in pixels —
        /// becomes `StoredTileset::tile_size`, the tilemap's placement
        /// pitch. Required — the importer rejects explicit-mode sidecars
        /// without it: sprite rects can be oversized relative to the cell
        /// (rendered via per-tile anchors), so the pitch cannot be inferred
        /// from them. `Option` only because this enum flattens into an
        /// `Option<SlicingMode>` field, where serde turns a missing
        /// required field into `mode: None` instead of a parse error.
        #[serde(default)]
        cell_size: Option<[u32; 2]>,
    },
}

impl SlicingMode {
    /// Extract grid parameters if this is the `Grid` variant.
    pub fn as_grid_params(&self) -> Option<GridParams> {
        match self {
            SlicingMode::Grid {
                cell_size,
                padding,
                offset,
            } => Some(GridParams {
                cell_size: *cell_size,
                padding: *padding,
                offset: *offset,
            }),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Raw TOML schema structs
// ---------------------------------------------------------------------------

/// Override for the compressed texture format on a tileset import.
///
/// When omitted, the per-platform profile chooses the format (BC on
/// desktop, ASTC on mobile, ETC2 on web). Projects that hit encoder
/// bugs on a specific atlas — for instance, some encoders crash on
/// very large multi-source composites with many solid-alpha blocks —
/// can pin `format = "original"` to ship the texture uncompressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TilesetFormatOverride {
    /// Ship the texture uncompressed as RGBA8.
    Original,
    /// Force BC7 (desktop default; redundant when on desktop).
    Bc,
    /// Force ASTC 4x4 (mobile default; redundant when on mobile).
    Astc,
    /// Force ETC2 RGBA (web default; redundant when on web).
    Etc2,
}

/// `[texture]` sub-table of a `.tilesetimport` file.
///
/// Every field is `Option<T>` so partial sidecars work. Defaults are applied
/// during merging, not here.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct TilesetTextureSettings {
    #[serde(default)]
    pub filter: Option<TilesetFilter>,
    #[serde(default)]
    pub wrap: Option<TilesetWrap>,
    #[serde(default)]
    pub color_space: Option<TilesetColorSpace>,
    #[serde(default)]
    pub premultiplied: Option<bool>,
    /// Atlas padding between tiles when repacking, in pixels.
    #[serde(default)]
    pub padding: Option<u32>,
    /// Override the per-platform compressed format. `None` keeps the
    /// platform profile's choice.
    #[serde(default)]
    pub format: Option<TilesetFormatOverride>,
}

impl TilesetTextureSettings {
    /// In-place merge: any `None` field on `self` takes the value from `other`.
    pub fn merge_from(&mut self, other: TilesetTextureSettings) {
        self.filter = self.filter.or(other.filter);
        self.wrap = self.wrap.or(other.wrap);
        self.color_space = self.color_space.or(other.color_space);
        self.premultiplied = self.premultiplied.or(other.premultiplied);
        self.padding = self.padding.or(other.padding);
        self.format = self.format.or(other.format);
    }

    /// Apply engine defaults for any field still `None` after merging.
    pub fn apply_defaults(&mut self) {
        if self.filter.is_none() {
            self.filter = Some(TilesetFilter::Nearest);
        }
        if self.wrap.is_none() {
            self.wrap = Some(TilesetWrap::Clamp);
        }
        if self.color_space.is_none() {
            self.color_space = Some(TilesetColorSpace::Srgb);
        }
        if self.premultiplied.is_none() {
            self.premultiplied = Some(true);
        }
        if self.padding.is_none() {
            self.padding = Some(1);
        }
    }
}

/// `[tileset]` sub-table of a `.tilesetimport` file.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct TilesetSliceSettings {
    /// Slicing mode. When absent the sidecar is incomplete (an error will
    /// surface when slicing is attempted).
    #[serde(default, flatten)]
    pub mode: Option<SlicingMode>,
    /// Optional string prepended to the generated tile name: `"{prefix}_{id}"`.
    #[serde(default)]
    pub name_prefix: Option<String>,
}

impl TilesetSliceSettings {
    /// In-place merge: any `None` field on `self` takes the value from `other`.
    pub fn merge_from(&mut self, other: TilesetSliceSettings) {
        if self.mode.is_none() {
            self.mode = other.mode;
        }
        if self.name_prefix.is_none() {
            self.name_prefix = other.name_prefix;
        }
    }
}

/// One entry in the `[[tile]]` array — per-tile overrides.
#[derive(Debug, Clone, Deserialize)]
pub struct TileOverride {
    /// Tile id (row-major in grid mode, caller-chosen in explicit mode).
    pub id: u16,
    /// Source-image pixel rect `[x, y, w, h]`. Required in explicit mode;
    /// ignored in grid mode (which derives rects from `cell_size`).
    #[serde(default)]
    pub rect: Option<[u32; 4]>,
    /// Anchor pixel from the tile rect's top-left (+Y down), forwarded to
    /// `StoredTileDef::anchor`. Absent = centred (uniform cell rendering).
    #[serde(default)]
    pub anchor: Option<[f32; 2]>,
    /// Override collision shape. If absent the default (no collision) applies.
    #[serde(default)]
    pub collision: Option<TileCollisionSettings>,
    /// Free-form per-tile properties, forwarded verbatim to `StoredTileDef`.
    #[serde(default)]
    pub properties: BTreeMap<String, toml::Value>,
}

/// Per-platform override layer. Mirrors `PlatformOverride` in `sprite_settings`.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct TilesetPlatformOverride {
    #[serde(default)]
    pub texture: TilesetTextureSettings,
    #[serde(default)]
    pub tileset: TilesetSliceSettings,
}

/// Top-level schema for a `<name>.png.tilesetimport` sidecar file.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct TilesetImportSettings {
    #[serde(default)]
    pub texture: TilesetTextureSettings,
    #[serde(default)]
    pub tileset: TilesetSliceSettings,
    /// `[[tile]]` per-tile override entries.
    #[serde(default, rename = "tile")]
    pub tiles: Vec<TileOverride>,
    /// `[platform.<name>]` overrides, keyed by platform name.
    #[serde(default)]
    pub platform: HashMap<String, TilesetPlatformOverride>,
}

// ---------------------------------------------------------------------------
// Layered merging
// ---------------------------------------------------------------------------

/// Parse `raw` TOML and apply layered merging for `active_platform`.
///
/// Priority order, highest first:
///   `[platform.<active_platform>]` overlay  >  top-level `[texture]`/`[tileset]`  >  engine defaults
///
/// The implementation starts each field from the platform overlay (if present),
/// fills any unset fields from the top-level layer, then fills any still-unset
/// fields from engine defaults. The `[[tile]]` array is read from the top level
/// only — it is not overridable per platform (matching how `sprite_settings`
/// treats `[[sprite.frames]]`).
pub fn merge_with_defaults(
    raw: &str,
    active_platform: &str,
) -> Result<TilesetImportSettings, TilesetSettingsError> {
    let mut parsed: TilesetImportSettings = toml::from_str(raw)?;

    // Platform overlay is the highest-priority layer: seed `texture` and
    // `tileset` with the overlay's values, then `merge_from` the top-level
    // to fill any fields the overlay left unset.
    if let Some(over) = parsed.platform.get(active_platform).cloned() {
        let mut texture = over.texture;
        texture.merge_from(parsed.texture.clone());
        parsed.texture = texture;

        let mut tileset = over.tileset;
        tileset.merge_from(parsed.tileset.clone());
        parsed.tileset = tileset;
    }

    // Engine defaults are the lowest-priority layer — applied last so they only
    // fill fields no higher layer set.
    parsed.texture.apply_defaults();

    Ok(parsed)
}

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

    // Helper: parse + merge for a given platform.
    fn merge(raw: &str, platform: &str) -> TilesetImportSettings {
        merge_with_defaults(raw, platform).expect("merge_with_defaults failed")
    }

    // -----------------------------------------------------------------------
    // Schema parsing and defaults
    // -----------------------------------------------------------------------

    #[test]
    fn minimal_grid_sidecar_applies_texture_defaults() {
        let raw = r#"
[tileset]
mode = "grid"
cell_size = [16, 16]
"#;
        let settings = merge(raw, "desktop");

        // SlicingMode parsed correctly.
        let mode = settings.tileset.mode.expect("mode should be set");
        assert_eq!(
            mode,
            SlicingMode::Grid {
                cell_size: [16, 16],
                padding: 0,
                offset: [0, 0],
            }
        );

        // Texture defaults applied.
        assert_eq!(settings.texture.filter, Some(TilesetFilter::Nearest));
        assert_eq!(settings.texture.wrap, Some(TilesetWrap::Clamp));
        assert_eq!(settings.texture.color_space, Some(TilesetColorSpace::Srgb));
        assert_eq!(settings.texture.premultiplied, Some(true));
        assert_eq!(settings.texture.padding, Some(1));
    }

    // -----------------------------------------------------------------------
    // Layered merging
    // -----------------------------------------------------------------------

    #[test]
    fn platform_override_wins_over_top_level() {
        let raw = r#"
[texture]
filter = "linear"

[platform.web]
texture.filter = "nearest"
"#;
        let desktop = merge(raw, "desktop");
        let web = merge(raw, "web");

        assert_eq!(desktop.texture.filter, Some(TilesetFilter::Linear));
        assert_eq!(web.texture.filter, Some(TilesetFilter::Nearest));
    }

    #[test]
    fn platform_override_does_not_affect_other_platforms() {
        let raw = r#"
[texture]
filter = "linear"

[platform.mobile]
texture.filter = "nearest"
"#;
        assert_eq!(
            merge(raw, "desktop").texture.filter,
            Some(TilesetFilter::Linear)
        );
        assert_eq!(
            merge(raw, "mobile").texture.filter,
            Some(TilesetFilter::Nearest)
        );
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
    // TOML round-trip: TiledJson variant
    // -----------------------------------------------------------------------

    #[test]
    fn tiled_json_mode_parses_source_path() {
        let raw = r#"
[tileset]
mode = "tiled_json"
source = "terrain.tsj"
"#;
        let settings = merge(raw, "desktop");
        match settings.tileset.mode {
            Some(SlicingMode::TiledJson { source }) => {
                assert_eq!(source, "terrain.tsj");
            }
            other => panic!("expected TiledJson, got {other:?}"),
        }
    }

    // -----------------------------------------------------------------------
    // Explicit slicing
    // -----------------------------------------------------------------------

    #[test]
    fn explicit_mode_parses_from_toml() {
        let raw = r#"
[tileset]
mode = "explicit"
cell_size = [192, 96]

[[tile]]
id = 16
rect = [1061, 2698, 192, 96]
properties = { offset_x = 96, offset_y = 48 }

[[tile]]
id = 17
rect = [1798, 2682, 192, 96]
"#;
        let settings = merge(raw, "desktop");
        assert!(matches!(
            settings.tileset.mode,
            Some(SlicingMode::Explicit {
                cell_size: Some([192, 96])
            })
        ));
        assert_eq!(settings.tiles.len(), 2);
        assert_eq!(settings.tiles[0].id, 16);
        assert_eq!(settings.tiles[0].rect, Some([1061, 2698, 192, 96]));
        assert_eq!(
            settings.tiles[0].properties.get("offset_x"),
            Some(&toml::Value::Integer(96))
        );
        assert_eq!(settings.tiles[1].rect, Some([1798, 2682, 192, 96]));
    }

    #[test]
    fn explicit_mode_without_cell_size_parses_to_none_cell_size() {
        // serde's Option-flatten cannot hard-error on the missing field, so
        // the schema carries `cell_size: None` and the importer rejects it
        // (covered by the tileset_importer test).
        let raw = r#"
[tileset]
mode = "explicit"

[[tile]]
id = 0
rect = [0, 0, 16, 16]
"#;
        let settings = merge(raw, "desktop");
        assert!(matches!(
            settings.tileset.mode,
            Some(SlicingMode::Explicit { cell_size: None })
        ));
    }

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

    #[test]
    fn tileset_table_without_mode_parses_to_none() {
        // [tileset] table present but no `mode` key — should deserialise to
        // mode: None without a parse error. Downstream code is responsible
        // for treating mode-less sidecars as incomplete.
        let raw = r#"
[tileset]
name_prefix = "wall"
"#;
        let settings = merge_with_defaults(raw, "desktop").expect("parse");
        assert!(
            settings.tileset.mode.is_none(),
            "expected mode: None, got {:?}",
            settings.tileset.mode
        );
        assert_eq!(settings.tileset.name_prefix.as_deref(), Some("wall"));
    }
}
