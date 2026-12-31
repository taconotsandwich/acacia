//! Sidecar TOML schema and layered merging for the `.tilesetimport` file
//! format.
//!
//! # Design: dependency on `acacia-tilemap`
//!
//! `acacia-import` can safely depend on `acacia-tilemap` because `acacia-tilemap`
//! does not (transitively) depend on `acacia-import`. Adding the path dependency
//! in `Cargo.toml` creates no cycle. Because there is no cycle risk,
//! [`crate::tileset_slicing::to_stored_tileset`] uses `acacia_tilemap::StoredTileset2D`,
//! `StoredTileDef2D`, and `StoredTileCollision2D` directly rather than duplicating
//! those shapes here. The atlas `AssetId` is a caller-supplied parameter; the
//! importer resolves the packed atlas handle and fills it in.
//!
//! # Layered merging
//!
//! Mirrors `sprite_settings`: every field on texture and tileset sub-structs is
//! `Option<T>` and defaults come from `#[serde(default)]`. The merge order is:
//!   built-in defaults → `[texture]` / `[tileset]` top-level → `[platform.<active>]`
//!
//! The highest layer that sets a field wins.
//!
//! Grid/explicit slicing algorithms and the `StoredTileset2D` bridge live in
//! [`crate::tileset_slicing`].

use std::collections::BTreeMap;
use std::collections::HashMap;

use acacia_render2d::DEFAULT_PIXELS_PER_UNIT;
use acacia_tilemap::tileset::{StoredTileCollision2D, StoredTileNavigation2D, StoredTileOccluder2D};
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

    /// An explicit tile rectangle is empty or extends beyond the image bounds.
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

    /// `[texture] pixels_per_unit` was zero, negative, or not finite.
    #[error("texture.pixels_per_unit must be finite and greater than zero")]
    InvalidPixelsPerUnit,
}

// ---------------------------------------------------------------------------
// `[texture]` sidecar settings
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Collision settings (TOML-serialisable mirror of StoredTileCollision2D)
// ---------------------------------------------------------------------------

/// Per-tile collision setting expressed in the sidecar.
///
/// When the `[[tile]]` entry omits the `collision` field, the tile has no
/// collision (equivalent to `None` on `StoredTileDef2D::collision`).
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
    /// collision, which `StoredTileDef2D` stores as `collision: None`.
    pub fn to_stored(&self) -> Option<StoredTileCollision2D> {
        match self {
            TileCollisionSettings::Simple(SimpleCollision::Full) => Some(StoredTileCollision2D::Full),
            TileCollisionSettings::Simple(SimpleCollision::None) => None,
            TileCollisionSettings::Shape { vertices } => Some(StoredTileCollision2D::Shape {
                points: vertices.clone(),
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum TileNavigationSettings {
    Keyword(TileNavigationKeyword),
    Polygons {
        polygons: Vec<Vec<[f32; 2]>>,
        #[serde(default)]
        area: u8,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TileNavigationKeyword {
    Full,
    None,
}

impl TileNavigationSettings {
    pub fn to_stored(&self) -> Option<StoredTileNavigation2D> {
        match self {
            Self::Keyword(TileNavigationKeyword::Full) => Some(StoredTileNavigation2D::Full { area: 0 }),
            Self::Keyword(TileNavigationKeyword::None) => None,
            Self::Polygons { polygons, area } => Some(StoredTileNavigation2D::Polygons {
                polygons: polygons.clone(),
                area: *area,
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(untagged)]
pub enum TileOccluderSettings {
    Keyword(TileOccluderKeyword),
    Polygons { polygons: Vec<Vec<[f32; 2]>> },
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TileOccluderKeyword {
    SameAsCollision,
    None,
}

impl TileOccluderSettings {
    pub fn to_stored(&self) -> Option<StoredTileOccluder2D> {
        match self {
            Self::Keyword(TileOccluderKeyword::SameAsCollision) => Some(StoredTileOccluder2D::SameAsCollision {}),
            Self::Keyword(TileOccluderKeyword::None) => None,
            Self::Polygons { polygons } => Some(StoredTileOccluder2D::Polygons {
                polygons: polygons.clone(),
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
    /// The importer parses this source through the strict Tiled tileset path.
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
        /// becomes `StoredTileset2D::tile_size`, the tilemap's placement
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
/// `[texture]` sub-table of a `.tilesetimport` file.
///
/// Every field is `Option<T>` so partial sidecars work. Defaults are applied
/// during merging, not here.
#[derive(Debug, Default, Clone, Deserialize)]
pub struct TilesetTextureSettings {
    #[serde(default)]
    pub filter: Option<acacia_core::FilterMode>,
    #[serde(default)]
    pub wrap: Option<acacia_core::TextureWrapMode>,
    #[serde(default)]
    pub color_space: Option<acacia_core::TextureColorSpace>,
    #[serde(default)]
    pub premultiplied: Option<bool>,
    /// Atlas padding between tiles when repacking, in pixels.
    #[serde(default)]
    pub padding: Option<u32>,
    /// Override the per-platform compressed format. `None` keeps the
    /// platform profile's choice.
    #[serde(default)]
    pub format: Option<acacia_asset::TextureFormatOverride>,
    /// Art pixels that span one world unit on every emitted tile sprite.
    /// `None` keeps the 2D convention of [`DEFAULT_PIXELS_PER_UNIT`].
    #[serde(default)]
    pub pixels_per_unit: Option<f32>,
    /// Optional companion normal-map image path, relative to the descriptor.
    /// When omitted, the importer auto-discovers a sibling `<stem>_n.<ext>`
    /// or `<stem>_normal.<ext>` image next to the source tileset image.
    #[serde(default)]
    pub normal_map: Option<String>,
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
        self.pixels_per_unit = self.pixels_per_unit.or(other.pixels_per_unit);
        self.normal_map = self.normal_map.take().or(other.normal_map);
    }

    /// Apply engine defaults for any field still `None` after merging.
    pub fn apply_defaults(&mut self) {
        if self.filter.is_none() {
            self.filter = Some(acacia_core::FilterMode::Nearest);
        }
        if self.wrap.is_none() {
            self.wrap = Some(acacia_core::TextureWrapMode::Clamp);
        }
        if self.color_space.is_none() {
            self.color_space = Some(acacia_core::TextureColorSpace::Srgb);
        }
        if self.premultiplied.is_none() {
            self.premultiplied = Some(true);
        }
        if self.padding.is_none() {
            self.padding = Some(1);
        }
        if self.pixels_per_unit.is_none() {
            self.pixels_per_unit = Some(DEFAULT_PIXELS_PER_UNIT);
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
    /// `StoredTileDef2D::anchor`. Absent = centred (uniform cell rendering).
    #[serde(default)]
    pub anchor: Option<[f32; 2]>,
    /// Override collision shape. If absent the default (no collision) applies.
    #[serde(default)]
    pub collision: Option<TileCollisionSettings>,
    #[serde(default)]
    pub navigation: Option<TileNavigationSettings>,
    #[serde(default)]
    pub occluder: Option<TileOccluderSettings>,
    /// Free-form per-tile properties, forwarded verbatim to `StoredTileDef2D`.
    #[serde(default)]
    pub properties: BTreeMap<String, acacia_binary::Value>,
    /// The node asset the tilemap spawns on each cell that holds the tile:
    /// an asset id or an asset key. Absent = no scene.
    #[serde(default)]
    pub scene: Option<String>,
    /// Whether the tile draws its sprite. Absent = it draws.
    #[serde(default)]
    pub draw: Option<bool>,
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
pub fn merge_with_defaults(raw: &str, active_platform: &str) -> Result<TilesetImportSettings, TilesetSettingsError> {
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

    match parsed.texture.pixels_per_unit {
        Some(value) if value.is_finite() && value > 0.0 => {}
        _ => return Err(TilesetSettingsError::InvalidPixelsPerUnit),
    }

    Ok(parsed)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/tileset_settings/mod.rs"]
mod tests;
