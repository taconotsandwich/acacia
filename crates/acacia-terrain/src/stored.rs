//! Baked descriptor types and validation for `acacia.terrain.terraindata`
//! assets.
//!
//! Authored `.acaciadata` TOML files are resolved by `TerrainDataImporter`
//! in `acacia-terrain3d-import` and baked as `AVAL` binary-value payloads
//! carrying [`StoredTerrainData`]. [`crate::TerrainDataLoader`] decodes and
//! validates those payloads into [`crate::TerrainData`].

use std::collections::BTreeSet;

use acacia_core::{AssetId, HeightmapFormat};
use acacia_ecs::CollisionFilter;
use serde::{Deserialize, Serialize};

use crate::hole_mask::HOLE_SENTINEL_HEIGHT;
use crate::{MAX_GRID_AXIS, MAX_LAYERS, MAX_RESOLUTION, is_power_of_two_plus_one_resolution};

/// Baked `acacia.terrain.terraindata` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTerrainData {
    /// The `.acaciadata` envelope's asset type header.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    /// Required `[terrain]` section.
    pub terrain: StoredTerrainHeader,
    /// `[[layers]]` array. Defaults to empty when omitted.
    #[serde(default)]
    pub layers: Vec<StoredTerrainLayer>,
    /// Required `[physics]` section.
    pub physics: StoredPhysicsSection,
    /// `[[tiles]]` array mapping tile coordinates to `.terrain-tile` asset ids.
    #[serde(default)]
    pub tiles: Vec<StoredTerrainTile>,
}

/// Contents of the `[terrain]` table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTerrainHeader {
    /// `[grid_x, grid_y]` tile count.
    pub grid_size: [u32; 2],
    /// World-space length of one tile edge in metres.
    pub tile_world_size: f32,
    /// `[min, max]` range used to decode [`HeightmapFormat::R16Unorm`].
    pub height_range: [f32; 2],
    /// Vertices per tile edge for the heightmap.
    pub heightmap_resolution: u32,
    /// Heightmap wire format.
    pub heightmap_format: HeightmapFormat,
    /// Vertices per tile edge for splatmaps.
    pub splatmap_resolution: u32,
    /// Vertices per tile edge for the Rapier heightfield collider. Zero
    /// selects the runtime's automatic half-resolution policy.
    pub collision_resolution: u32,
}

/// Contents of the required `[physics]` table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredPhysicsSection {
    /// Terrain collider friction.
    pub friction: f32,
    /// Terrain collider restitution.
    pub restitution: f32,
    /// Required `[physics.collision_filter]` table: the membership and mask
    /// bits of every tile collider, stored as a collider's `[filter]` is.
    pub collision_filter: CollisionFilter,
}

/// One `[[layers]]` entry with resolved texture asset ids.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTerrainLayer {
    /// Human-readable layer name.
    pub name: String,
    /// Base-colour texture asset id.
    pub albedo: AssetId,
    /// Optional tangent-space normal texture asset id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal: Option<AssetId>,
    /// Constant roughness when `roughness_map` is absent.
    pub roughness: f32,
    /// Optional roughness texture asset id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roughness_map: Option<AssetId>,
    /// `[tile_x, tile_y]` UV tiling scale.
    pub tiling: [f32; 2],
    /// Height-weighted blend bias in `[0, 1]`.
    pub height_scale: f32,
    /// Optional height texture asset id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height_map: Option<AssetId>,
}

/// One `[[tiles]]` entry mapping a grid cell to its `.terrain-tile` asset id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTerrainTile {
    /// `[x, y]` tile grid coordinate within `terrain.grid_size`.
    pub coord: [u32; 2],
    /// Baked `.terrain-tile` asset id.
    pub tile: AssetId,
}

/// Why a [`StoredTerrainData`] failed semantic validation.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum TerrainDataValidationError {
    #[error("terrain has {count} layers, exceeds MAX_LAYERS={MAX_LAYERS}")]
    TooManyLayers { count: usize },
    #[error("grid_size must be non-zero, got [{}, {}]", grid_size[0], grid_size[1])]
    ZeroGridSize { grid_size: [u32; 2] },
    #[error("grid_size must be at most {MAX_GRID_AXIS} per axis, got [{}, {}]", grid_size[0], grid_size[1])]
    GridSizeTooLarge { grid_size: [u32; 2] },
    #[error("tile_world_size must be finite and positive, got {value}")]
    InvalidTileWorldSize { value: f32 },
    #[error("{field} must be in 1..={MAX_RESOLUTION}, got {value}")]
    ResolutionOutOfRange { field: &'static str, value: u32 },
    #[error("heightmap_resolution must be a power of two plus one, got {value}")]
    HeightmapResolutionShape { value: u32 },
    #[error("collision_resolution must be 0 (auto) or in 1..={MAX_RESOLUTION}, got {value}")]
    CollisionResolutionOutOfRange { value: u32 },
    #[error("height_range must be finite, got [{}, {}]", range[0], range[1])]
    NonFiniteHeightRange { range: [f32; 2] },
    #[error("height_range min must be < max, got [{}, {}]", range[0], range[1])]
    InvertedHeightRange { range: [f32; 2] },
    #[error("height_range min must not equal the terrain hole sentinel ({HOLE_SENTINEL_HEIGHT})")]
    HoleSentinelHeightRange,
    #[error("[physics].friction must be finite and non-negative, got {value}")]
    InvalidFriction { value: f32 },
    #[error("[physics].restitution must be finite in [0.0, 1.0], got {value}")]
    InvalidRestitution { value: f32 },
    #[error("layers[{index}].roughness must be finite in [0.0, 1.0], got {value}")]
    InvalidLayerRoughness { index: usize, value: f32 },
    #[error("layers[{index}].height_scale must be finite in [0.0, 1.0], got {value}")]
    InvalidLayerHeightScale { index: usize, value: f32 },
    #[error("layers[{index}].{axis} must be finite and positive, got {value}")]
    InvalidLayerTiling {
        index: usize,
        axis: &'static str,
        value: f32,
    },
    #[error("layers[{index}].{field} must not be nil")]
    NilLayerTexture { index: usize, field: &'static str },
    #[error(
        "tiles[{index}].coord [{}, {}] is outside grid_size [{}, {}]",
        coord[0],
        coord[1],
        grid_size[0],
        grid_size[1]
    )]
    TileCoordOutOfBounds {
        index: usize,
        coord: [u32; 2],
        grid_size: [u32; 2],
    },
    #[error("tiles[{index}].coord [{}, {}] is duplicated", coord[0], coord[1])]
    DuplicateTileCoord { index: usize, coord: [u32; 2] },
    #[error("tiles[{index}].tile must not be nil")]
    NilTileAsset { index: usize },
}

/// Validate header, physics, layer and tile invariants shared between
/// `TerrainDataImporter` and [`crate::TerrainDataLoader`].
pub fn validate_stored_terrain_data(stored: &StoredTerrainData) -> Result<(), TerrainDataValidationError> {
    if stored.layers.len() > MAX_LAYERS {
        return Err(TerrainDataValidationError::TooManyLayers {
            count: stored.layers.len(),
        });
    }
    validate_header(&stored.terrain)?;
    validate_physics(&stored.physics)?;
    for (index, layer) in stored.layers.iter().enumerate() {
        validate_layer(layer, index)?;
    }
    validate_tiles(&stored.tiles, stored.terrain.grid_size)?;
    Ok(())
}

/// Validate only the `[terrain]` header table.
pub fn validate_stored_header(header: &StoredTerrainHeader) -> Result<(), TerrainDataValidationError> {
    validate_header(header)
}

/// Validate only the `[physics]` table.
pub fn validate_stored_physics(physics: &StoredPhysicsSection) -> Result<(), TerrainDataValidationError> {
    validate_physics(physics)
}

fn validate_header(header: &StoredTerrainHeader) -> Result<(), TerrainDataValidationError> {
    if header.grid_size[0] == 0 || header.grid_size[1] == 0 {
        return Err(TerrainDataValidationError::ZeroGridSize {
            grid_size: header.grid_size,
        });
    }
    if header.grid_size[0] > MAX_GRID_AXIS || header.grid_size[1] > MAX_GRID_AXIS {
        return Err(TerrainDataValidationError::GridSizeTooLarge {
            grid_size: header.grid_size,
        });
    }
    if !(header.tile_world_size.is_finite() && header.tile_world_size > 0.0) {
        return Err(TerrainDataValidationError::InvalidTileWorldSize {
            value: header.tile_world_size,
        });
    }
    for (field, value) in [
        ("heightmap_resolution", header.heightmap_resolution),
        ("splatmap_resolution", header.splatmap_resolution),
    ] {
        if value == 0 || value > MAX_RESOLUTION {
            return Err(TerrainDataValidationError::ResolutionOutOfRange { field, value });
        }
    }
    if !is_power_of_two_plus_one_resolution(header.heightmap_resolution) {
        return Err(TerrainDataValidationError::HeightmapResolutionShape {
            value: header.heightmap_resolution,
        });
    }
    if header.collision_resolution > MAX_RESOLUTION {
        return Err(TerrainDataValidationError::CollisionResolutionOutOfRange {
            value: header.collision_resolution,
        });
    }
    let range = header.height_range;
    if !(range[0].is_finite() && range[1].is_finite()) {
        return Err(TerrainDataValidationError::NonFiniteHeightRange { range });
    }
    if range[0] >= range[1] {
        return Err(TerrainDataValidationError::InvertedHeightRange { range });
    }
    if range[0] == HOLE_SENTINEL_HEIGHT {
        return Err(TerrainDataValidationError::HoleSentinelHeightRange);
    }
    Ok(())
}

fn validate_physics(physics: &StoredPhysicsSection) -> Result<(), TerrainDataValidationError> {
    if !(physics.friction.is_finite() && physics.friction >= 0.0) {
        return Err(TerrainDataValidationError::InvalidFriction {
            value: physics.friction,
        });
    }
    if !(physics.restitution.is_finite() && (0.0..=1.0).contains(&physics.restitution)) {
        return Err(TerrainDataValidationError::InvalidRestitution {
            value: physics.restitution,
        });
    }
    Ok(())
}

fn validate_layer(layer: &StoredTerrainLayer, index: usize) -> Result<(), TerrainDataValidationError> {
    if !(layer.roughness.is_finite() && (0.0..=1.0).contains(&layer.roughness)) {
        return Err(TerrainDataValidationError::InvalidLayerRoughness {
            index,
            value: layer.roughness,
        });
    }
    if !(layer.height_scale.is_finite() && (0.0..=1.0).contains(&layer.height_scale)) {
        return Err(TerrainDataValidationError::InvalidLayerHeightScale {
            index,
            value: layer.height_scale,
        });
    }
    for (axis_index, axis) in ["tiling.x", "tiling.y"].into_iter().enumerate() {
        let value = layer.tiling[axis_index];
        if !(value.is_finite() && value > 0.0) {
            return Err(TerrainDataValidationError::InvalidLayerTiling { index, axis, value });
        }
    }
    if layer.albedo == AssetId::NIL {
        return Err(TerrainDataValidationError::NilLayerTexture { index, field: "albedo" });
    }
    for (field, id) in [
        ("normal", layer.normal),
        ("roughness_map", layer.roughness_map),
        ("height_map", layer.height_map),
    ] {
        if id == Some(AssetId::NIL) {
            return Err(TerrainDataValidationError::NilLayerTexture { index, field });
        }
    }
    Ok(())
}

fn validate_tiles(tiles: &[StoredTerrainTile], grid_size: [u32; 2]) -> Result<(), TerrainDataValidationError> {
    let mut seen = BTreeSet::new();
    for (index, entry) in tiles.iter().enumerate() {
        if entry.coord[0] >= grid_size[0] || entry.coord[1] >= grid_size[1] {
            return Err(TerrainDataValidationError::TileCoordOutOfBounds {
                index,
                coord: entry.coord,
                grid_size,
            });
        }
        if !seen.insert(entry.coord) {
            return Err(TerrainDataValidationError::DuplicateTileCoord {
                index,
                coord: entry.coord,
            });
        }
        if entry.tile == AssetId::NIL {
            return Err(TerrainDataValidationError::NilTileAsset { index });
        }
    }
    Ok(())
}
