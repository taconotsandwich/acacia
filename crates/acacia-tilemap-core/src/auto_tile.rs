//! Shared auto-tile data model, stored TOML/AVAL representation, validation,
//! and script error type shared by `acacia-tilemap` (2D) and `acacia-tilemap3d` (3D).

use acacia_core::Color;
use serde::{Deserialize, Serialize};

/// Maximum number of terrains in a single [`AutoTileSet`].
///
/// Terrain indices fit in `0..=254` (`u8`) while stored peering arrays use
/// `-1` for empty / outside-set positions.
pub const MAX_AUTO_TILE_TERRAINS: usize = 255;

/// Number of horizontal peering slots for 4-sided grids (Square, Isometric,
/// Staggered): sides `0..4` followed by corners `4..8`.
pub const PEERING_SLOTS_4_SIDED: usize = 8;

/// Number of horizontal peering slots for Hexagonal grids: 6 sides or 6
/// vertices in `0..6` (runtime slots `6..8` are always `None`).
pub const PEERING_SLOTS_HEX: usize = 6;

/// Default random tie-breaking weight for an [`AutoTile`].
pub const DEFAULT_AUTO_TILE_WEIGHT: f32 = 1.0;

/// Errors returned by 2D and 3D runtime auto-tile operations.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum AutoTileError {
    #[error("auto-tile set {set} is out of range for tileset with {count} set(s)")]
    #[non_exhaustive]
    SetOutOfRange { set: u32, count: usize },
    #[error("auto-tile terrain {terrain} is out of range for set {set} with {count} terrain(s)")]
    #[non_exhaustive]
    TerrainOutOfRange { set: u32, terrain: u32, count: usize },
    #[error("auto-tile set {set} has no tile for terrain {terrain}")]
    #[non_exhaustive]
    NoTile { set: u32, terrain: u32 },
    #[error("auto-tile operation would overflow tilemap cell bounds")]
    BoundsOverflow,
    #[error("auto-tile operation failed to allocate tilemap storage")]
    BoundsAllocation,
}

/// Typed error code written to the `out_error` parameter of 2D and 3D
/// auto-tile C ABI exports, mirrored by `Acacia.Engine.Tilemap.AutoTileFfiError`.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AutoTileFfiError {
    None = 0,
    SetOutOfRange = 1,
    TerrainOutOfRange = 2,
    NoTile = 3,
    BoundsOverflow = 4,
    BoundsAllocation = 5,
    TilesetNotLoaded = 6,
}

impl AutoTileFfiError {
    /// Every variant with its canonical name and wire code, in numeric order.
    pub const ALL: [(Self, &'static str, u8); 7] = [
        (Self::None, "None", 0),
        (Self::SetOutOfRange, "SetOutOfRange", 1),
        (Self::TerrainOutOfRange, "TerrainOutOfRange", 2),
        (Self::NoTile, "NoTile", 3),
        (Self::BoundsOverflow, "BoundsOverflow", 4),
        (Self::BoundsAllocation, "BoundsAllocation", 5),
        (Self::TilesetNotLoaded, "TilesetNotLoaded", 6),
    ];

    /// Exhaustively map a runtime [`AutoTileError`] to its C ABI error code.
    pub const fn from_auto_tile_error(error: &AutoTileError) -> Self {
        match error {
            AutoTileError::SetOutOfRange { .. } => Self::SetOutOfRange,
            AutoTileError::TerrainOutOfRange { .. } => Self::TerrainOutOfRange,
            AutoTileError::NoTile { .. } => Self::NoTile,
            AutoTileError::BoundsOverflow => Self::BoundsOverflow,
            AutoTileError::BoundsAllocation => Self::BoundsAllocation,
        }
    }
}

/// Which neighbor positions an [`AutoTileSet`] matches when solving cells.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoTileMode {
    #[default]
    Corners,
    Sides,
    CornersAndSides,
}

/// One named terrain entry inside an [`AutoTileSet`].
#[derive(Debug, Clone, PartialEq)]
pub struct AutoTileTerrain {
    pub name: String,
    pub color: Color,
}

/// Allowed tile transformations when the auto-tile solver generates candidates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoTileTransforms {
    #[serde(default)]
    pub flip_horizontal: bool,
    #[serde(default)]
    pub flip_vertical: bool,
    #[serde(default)]
    pub rotate: bool,
    #[serde(default)]
    pub prefer_untransformed: bool,
}

impl AutoTileTransforms {
    /// Returns `true` when every transform flag is off.
    pub fn is_default(&self) -> bool {
        !self.flip_horizontal && !self.flip_vertical && !self.rotate && !self.prefer_untransformed
    }
}

/// A set of terrains and matching rules shared by tiles in a tileset.
///
/// Every tileset's `AutoTileSet` belongs to one of two kinds, inferred from
/// the tiles that reference it (mixing the two within one set is a load-time
/// validation error):
///
/// - **Centered set** (every tile in the set has `AutoTile::terrain = Some(t)`):
///   each cell owns one center terrain `t` (for example, Godot terrain blobs,
///   wall sets, or 3D floor-and-wall sets).
/// - **Boundary / Wang set** (every tile in the set has `AutoTile::terrain = None`):
///   terrains live only on shared edges and/or corners (for example, Tiled
///   `corner`, `edge`, and `mixed` Wang sets).
///
/// Across both kinds, `None` in any peering slot always means **"empty cell or
/// cell whose tile does not belong to this set"** — never "any" or a wildcard.
/// Any peering slot unused by `(mode, grid)` must be `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct AutoTileSet {
    pub name: String,
    pub mode: AutoTileMode,
    pub terrains: Vec<AutoTileTerrain>,
    pub transforms: AutoTileTransforms,
}

/// Per-tile auto-tiling metadata attached to a 2D or 3D tile definition.
///
/// - `terrain`: `Some(t)` for a **Centered set** (every tile in `set` has
///   `Some`), or `None` for a **Boundary / Wang set** (every tile in `set` has
///   `None`). Mixing `Some` and `None` inside one set is rejected at load time.
/// - `peering`, `above`, `below`: terrain index at each active peering
///   position, or `None`. `None` always means **"empty cell or cell whose tile
///   does not belong to `set`"**, never "any" or wildcard. Slots unused by the
///   set's mode or grid must be `None`, and `above`/`below` must be `None` in
///   2D tilesets.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AutoTile {
    pub set: u32,
    pub terrain: Option<u8>,
    pub peering: [Option<u8>; PEERING_SLOTS_4_SIDED],
    pub above: Option<u8>,
    pub below: Option<u8>,
    pub weight: f32,
}

impl AutoTile {
    /// Create a default [`AutoTile`] belonging to `set` with all peering slots
    /// empty and unit weight.
    pub const fn empty(set: u32) -> Self {
        Self {
            set,
            terrain: None,
            peering: [None; PEERING_SLOTS_4_SIDED],
            above: None,
            below: None,
            weight: DEFAULT_AUTO_TILE_WEIGHT,
        }
    }
}

/// On-disk form of [`AutoTileTerrain`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredAutoTileTerrain {
    pub name: String,
    #[serde(default = "default_terrain_color")]
    pub color: [f32; 4],
}

/// On-disk form of [`AutoTileSet`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredAutoTileSet {
    pub name: String,
    pub mode: AutoTileMode,
    #[serde(default)]
    pub terrains: Vec<StoredAutoTileTerrain>,
    #[serde(default, skip_serializing_if = "AutoTileTransforms::is_default")]
    pub transforms: AutoTileTransforms,
}

/// On-disk form of [`AutoTile`].
///
/// `peering` stores `i16` values (`-1` for `None`, `0..=254` for a terrain
/// index) because TOML arrays cannot hold `null`. Its length is `8` for
/// 4-sided grids or `6` for hexagonal grids.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredAutoTile {
    pub set: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub terrain: Option<u8>,
    pub peering: Vec<i16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub above: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub below: Option<u8>,
    #[serde(default = "default_auto_tile_weight")]
    pub weight: f32,
}

/// Validation failure returned when converting stored or runtime auto-tile data.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum AutoTileValidationError {
    #[error("auto-tile set {set} defines {count} terrains, exceeding the maximum of {MAX_AUTO_TILE_TERRAINS}")]
    TooManyTerrains { set: usize, count: usize },
    #[error("auto-tile set {set} terrain {terrain} color {color:?} must have finite channels in 0..=1")]
    InvalidTerrainColor {
        set: usize,
        terrain: usize,
        color: [f32; 4],
    },
    #[error("tile {tile_id} references auto-tile set {set}, but the tileset defines {set_count} set(s)")]
    SetOutOfRange { tile_id: u32, set: u32, set_count: usize },
    #[error("tile {tile_id} auto-tile weight must be finite and greater than zero, got {weight}")]
    InvalidWeight { tile_id: u32, weight: f32 },
    #[error("tile {tile_id} sets vertical peering (`above` or `below`), which is only valid in 3D tilesets")]
    VerticalPeeringIn2D { tile_id: u32 },
    #[error(
        "tile {tile_id} peering array has length {len}, \
         expected {PEERING_SLOTS_HEX} (hex) or {PEERING_SLOTS_4_SIDED} (4-sided)"
    )]
    InvalidPeeringLength { tile_id: u32, len: usize },
    #[error(
        "tile {tile_id} peering slot {slot} value {value} is out of range for set {set} with {terrain_count} terrain(s)"
    )]
    PeeringTerrainOutOfRange {
        tile_id: u32,
        set: u32,
        slot: usize,
        value: i16,
        terrain_count: usize,
    },
    #[error("tile {tile_id} sets peering slot {slot}, which is unused in {mode:?} mode of set {set}")]
    UnusedPeeringSlot {
        tile_id: u32,
        set: u32,
        mode: AutoTileMode,
        slot: usize,
    },
    #[error("tile {tile_id} center terrain {terrain} is out of range for set {set} with {terrain_count} terrain(s)")]
    TerrainOutOfRange {
        tile_id: u32,
        set: u32,
        terrain: u8,
        terrain_count: usize,
    },
    #[error(
        "tile {tile_id} {direction} terrain {terrain} is out of range for set {set} with {terrain_count} terrain(s)"
    )]
    VerticalTerrainOutOfRange {
        tile_id: u32,
        set: u32,
        direction: &'static str,
        terrain: u8,
        terrain_count: usize,
    },
    #[error(
        "tile {tile_id} in auto-tile set {set} has peering length {actual}, \
         conflicting with earlier tile length {expected}"
    )]
    MixedPeeringLength {
        tile_id: u32,
        set: u32,
        expected: usize,
        actual: usize,
    },
    #[error(
        "auto-tile set {set} mixes tiles with a center terrain (tile {centered_tile_id}) \
         and tiles without one (tile {boundary_tile_id})"
    )]
    MixedCenterTerrain {
        set: u32,
        centered_tile_id: u32,
        boundary_tile_id: u32,
    },
}

impl AutoTileValidationError {
    /// Returns the set index when this failure belongs to an auto-tile set
    /// definition rather than a specific tile.
    pub fn set_index(&self) -> Option<usize> {
        match *self {
            Self::TooManyTerrains { set, .. } | Self::InvalidTerrainColor { set, .. } => Some(set),
            Self::MixedCenterTerrain { set, .. } => Some(set as usize),
            _ => None,
        }
    }

    /// Returns the tile id when this failure belongs to a specific tile.
    pub fn tile_id(&self) -> Option<u32> {
        match *self {
            Self::SetOutOfRange { tile_id, .. }
            | Self::InvalidWeight { tile_id, .. }
            | Self::VerticalPeeringIn2D { tile_id }
            | Self::InvalidPeeringLength { tile_id, .. }
            | Self::PeeringTerrainOutOfRange { tile_id, .. }
            | Self::UnusedPeeringSlot { tile_id, .. }
            | Self::TerrainOutOfRange { tile_id, .. }
            | Self::VerticalTerrainOutOfRange { tile_id, .. }
            | Self::MixedPeeringLength { tile_id, .. } => Some(tile_id),
            Self::TooManyTerrains { .. } | Self::InvalidTerrainColor { .. } | Self::MixedCenterTerrain { .. } => None,
        }
    }
}

/// Validate and convert stored auto-tile sets and per-tile metadata into
/// runtime forms.
///
/// Enforces terrain count (`<= 255`), finite sRGBA colors in `0..=1`, valid
/// set/terrain indices, finite positive weights, no vertical peering when
/// `allow_vertical` is `false`, peering length `6` (hex) or `8` (4-sided) with
/// unused slots set to `-1`, and consistent peering length and center-terrain
/// presence across every tile in one set.
pub fn validate_stored_auto_tiles<'a>(
    stored_sets: &[StoredAutoTileSet],
    stored_tiles: impl IntoIterator<Item = (u32, Option<&'a StoredAutoTile>)>,
    allow_vertical: bool,
) -> Result<(Vec<AutoTileSet>, Vec<Option<AutoTile>>), AutoTileValidationError> {
    let mut sets = Vec::with_capacity(stored_sets.len());
    for (set_index, set) in stored_sets.iter().enumerate() {
        validate_terrain_count(set_index, set.terrains.len())?;
        let mut terrains = Vec::with_capacity(set.terrains.len());
        for (terrain_index, terrain) in set.terrains.iter().enumerate() {
            validate_terrain_color(set_index, terrain_index, terrain.color)?;
            terrains.push(AutoTileTerrain {
                name: terrain.name.clone(),
                color: acacia_core::engine::color(
                    terrain.color[0],
                    terrain.color[1],
                    terrain.color[2],
                    terrain.color[3],
                ),
            });
        }
        sets.push(AutoTileSet {
            name: set.name.clone(),
            mode: set.mode,
            terrains,
            transforms: set.transforms,
        });
    }

    let mut expected_len: Vec<Option<usize>> = vec![None; sets.len()];
    let mut expected_centered: Vec<Option<(bool, u32)>> = vec![None; sets.len()];
    let mut tiles = Vec::new();

    for (tile_id, stored) in stored_tiles {
        let Some(tile) = stored else {
            tiles.push(None);
            continue;
        };
        let set_index = tile.set as usize;
        let Some(set) = sets.get(set_index) else {
            return Err(AutoTileValidationError::SetOutOfRange {
                tile_id,
                set: tile.set,
                set_count: sets.len(),
            });
        };
        validate_weight(tile_id, tile.weight)?;
        validate_vertical(
            tile_id,
            tile.set,
            tile.above,
            tile.below,
            set.terrains.len(),
            allow_vertical,
        )?;
        validate_center_terrain(tile_id, tile.set, tile.terrain, set.terrains.len())?;
        record_or_check_centered(
            &mut expected_centered[set_index],
            tile_id,
            tile.set,
            tile.terrain.is_some(),
        )?;

        let len = tile.peering.len();
        if len != PEERING_SLOTS_HEX && len != PEERING_SLOTS_4_SIDED {
            return Err(AutoTileValidationError::InvalidPeeringLength { tile_id, len });
        }
        if let Some(expected) = expected_len[set_index] {
            if expected != len {
                return Err(AutoTileValidationError::MixedPeeringLength {
                    tile_id,
                    set: tile.set,
                    expected,
                    actual: len,
                });
            }
        } else {
            expected_len[set_index] = Some(len);
        }

        let is_hex = len == PEERING_SLOTS_HEX;
        let mut peering = [None; PEERING_SLOTS_4_SIDED];
        for (slot, &raw) in tile.peering.iter().enumerate() {
            if raw == -1 {
                continue;
            }
            let Ok(terrain) = u8::try_from(raw) else {
                return Err(AutoTileValidationError::PeeringTerrainOutOfRange {
                    tile_id,
                    set: tile.set,
                    slot,
                    value: raw,
                    terrain_count: set.terrains.len(),
                });
            };
            if usize::from(terrain) >= set.terrains.len() {
                return Err(AutoTileValidationError::PeeringTerrainOutOfRange {
                    tile_id,
                    set: tile.set,
                    slot,
                    value: raw,
                    terrain_count: set.terrains.len(),
                });
            }
            if !is_slot_active(set.mode, is_hex, slot) {
                return Err(AutoTileValidationError::UnusedPeeringSlot {
                    tile_id,
                    set: tile.set,
                    mode: set.mode,
                    slot,
                });
            }
            peering[slot] = Some(terrain);
        }

        tiles.push(Some(AutoTile {
            set: tile.set,
            terrain: tile.terrain,
            peering,
            above: tile.above,
            below: tile.below,
            weight: tile.weight,
        }));
    }

    Ok((sets, tiles))
}

/// Validate runtime auto-tile sets and tiles constructed in memory.
pub fn validate_runtime_auto_tiles<'a>(
    sets: &[AutoTileSet],
    tiles: impl IntoIterator<Item = (u32, Option<&'a AutoTile>)>,
    allow_vertical: bool,
) -> Result<(), AutoTileValidationError> {
    for (set_index, set) in sets.iter().enumerate() {
        validate_terrain_count(set_index, set.terrains.len())?;
        for (terrain_index, terrain) in set.terrains.iter().enumerate() {
            let color = [
                terrain.color.r(),
                terrain.color.g(),
                terrain.color.b(),
                terrain.color.a(),
            ];
            validate_terrain_color(set_index, terrain_index, color)?;
        }
    }

    let mut expected_centered: Vec<Option<(bool, u32)>> = vec![None; sets.len()];
    for (tile_id, auto_tile) in tiles {
        let Some(tile) = auto_tile else {
            continue;
        };
        let set_index = tile.set as usize;
        let Some(set) = sets.get(set_index) else {
            return Err(AutoTileValidationError::SetOutOfRange {
                tile_id,
                set: tile.set,
                set_count: sets.len(),
            });
        };
        validate_weight(tile_id, tile.weight)?;
        validate_vertical(
            tile_id,
            tile.set,
            tile.above,
            tile.below,
            set.terrains.len(),
            allow_vertical,
        )?;
        validate_center_terrain(tile_id, tile.set, tile.terrain, set.terrains.len())?;
        record_or_check_centered(
            &mut expected_centered[set_index],
            tile_id,
            tile.set,
            tile.terrain.is_some(),
        )?;

        for (slot, entry) in tile.peering.iter().enumerate() {
            let Some(terrain) = *entry else {
                continue;
            };
            if usize::from(terrain) >= set.terrains.len() {
                return Err(AutoTileValidationError::PeeringTerrainOutOfRange {
                    tile_id,
                    set: tile.set,
                    slot,
                    value: i16::from(terrain),
                    terrain_count: set.terrains.len(),
                });
            }
            if set.mode == AutoTileMode::Sides && slot >= PEERING_SLOTS_HEX {
                return Err(AutoTileValidationError::UnusedPeeringSlot {
                    tile_id,
                    set: tile.set,
                    mode: set.mode,
                    slot,
                });
            }
        }
    }

    Ok(())
}

/// Returns whether peering `slot` (`0..8`) is active for `mode` and grid shape.
pub const fn is_slot_active(mode: AutoTileMode, is_hex: bool, slot: usize) -> bool {
    if is_hex {
        slot < PEERING_SLOTS_HEX
    } else {
        match mode {
            AutoTileMode::Sides => slot < 4,
            AutoTileMode::Corners => slot >= 4 && slot < PEERING_SLOTS_4_SIDED,
            AutoTileMode::CornersAndSides => slot < PEERING_SLOTS_4_SIDED,
        }
    }
}

fn validate_terrain_count(set: usize, count: usize) -> Result<(), AutoTileValidationError> {
    if count > MAX_AUTO_TILE_TERRAINS {
        return Err(AutoTileValidationError::TooManyTerrains { set, count });
    }
    Ok(())
}

fn validate_terrain_color(set: usize, terrain: usize, color: [f32; 4]) -> Result<(), AutoTileValidationError> {
    if !color.iter().all(|channel| (0.0..=1.0).contains(channel)) {
        return Err(AutoTileValidationError::InvalidTerrainColor { set, terrain, color });
    }
    Ok(())
}

fn validate_weight(tile_id: u32, weight: f32) -> Result<(), AutoTileValidationError> {
    if !weight.is_finite() || weight <= 0.0 {
        return Err(AutoTileValidationError::InvalidWeight { tile_id, weight });
    }
    Ok(())
}

fn validate_vertical(
    tile_id: u32,
    set: u32,
    above: Option<u8>,
    below: Option<u8>,
    terrain_count: usize,
    allow_vertical: bool,
) -> Result<(), AutoTileValidationError> {
    if !allow_vertical && (above.is_some() || below.is_some()) {
        return Err(AutoTileValidationError::VerticalPeeringIn2D { tile_id });
    }
    if let Some(terrain) = above
        && usize::from(terrain) >= terrain_count
    {
        return Err(AutoTileValidationError::VerticalTerrainOutOfRange {
            tile_id,
            set,
            direction: "above",
            terrain,
            terrain_count,
        });
    }
    if let Some(terrain) = below
        && usize::from(terrain) >= terrain_count
    {
        return Err(AutoTileValidationError::VerticalTerrainOutOfRange {
            tile_id,
            set,
            direction: "below",
            terrain,
            terrain_count,
        });
    }
    Ok(())
}

fn validate_center_terrain(
    tile_id: u32,
    set: u32,
    terrain: Option<u8>,
    terrain_count: usize,
) -> Result<(), AutoTileValidationError> {
    if let Some(terrain) = terrain
        && usize::from(terrain) >= terrain_count
    {
        return Err(AutoTileValidationError::TerrainOutOfRange {
            tile_id,
            set,
            terrain,
            terrain_count,
        });
    }
    Ok(())
}

fn record_or_check_centered(
    slot: &mut Option<(bool, u32)>,
    tile_id: u32,
    set: u32,
    is_centered: bool,
) -> Result<(), AutoTileValidationError> {
    if let Some((expected, first_tile_id)) = *slot {
        if expected != is_centered {
            let (centered_tile_id, boundary_tile_id) = if expected {
                (first_tile_id, tile_id)
            } else {
                (tile_id, first_tile_id)
            };
            return Err(AutoTileValidationError::MixedCenterTerrain {
                set,
                centered_tile_id,
                boundary_tile_id,
            });
        }
    } else {
        *slot = Some((is_centered, tile_id));
    }
    Ok(())
}

/// Canonical wire name of an [`AutoTileMode`], matching its `snake_case` serde
/// form (`"corners"`, `"sides"`, or `"corners_and_sides"`).
pub const fn auto_tile_mode_name(mode: AutoTileMode) -> &'static str {
    match mode {
        AutoTileMode::Corners => "corners",
        AutoTileMode::Sides => "sides",
        AutoTileMode::CornersAndSides => "corners_and_sides",
    }
}

/// Terrain index represented by `tile` for editor Pick operations.
///
/// Centered tiles return their center `terrain`. Boundary tiles return
/// `Some(t)` only when every non-`None` peering slot agrees on one terrain `t`
/// (solid terrain tiles); mixed transition tiles return `None`.
pub fn inferred_auto_tile_terrain(tile: &AutoTile, allow_vertical: bool) -> Option<u8> {
    if let Some(center) = tile.terrain {
        return Some(center);
    }
    let mut found: Option<u8> = None;
    let vertical = if allow_vertical {
        [tile.above, tile.below]
    } else {
        [None, None]
    };
    for slot in tile.peering.into_iter().chain(vertical).flatten() {
        match found {
            None => found = Some(slot),
            Some(prev) if prev == slot => {}
            Some(_) => return None,
        }
    }
    found
}

fn default_terrain_color() -> [f32; 4] {
    [1.0, 1.0, 1.0, 1.0]
}

fn default_auto_tile_weight() -> f32 {
    DEFAULT_AUTO_TILE_WEIGHT
}

#[cfg(test)]
#[path = "tests/auto_tile.rs"]
mod tests;
