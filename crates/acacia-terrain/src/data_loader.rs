//! Runtime [`AssetLoader`] for baked `acacia.terrain.terraindata` payloads.
//!
//! Decodes `AVAL` bytes produced by `TerrainDataImporter` and validates header,
//! physics, layer and tile invariants. Layer texture dependencies are carried
//! in `CatalogEntry::dependencies` (populated by `TerrainDataImporter` and
//! dropped on dedicated servers via `server_dropped_dependencies`), while
//! tiles are streamed on demand by `AssetId`.

use std::collections::BTreeMap;

use acacia_image::Texture;
use acacia_loader::Handle;
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use glam::{UVec2, Vec2};

use crate::data::TerrainData;
use crate::layer::TerrainLayer;
use crate::stored::{StoredTerrainData, validate_stored_terrain_data};

/// Loads baked `acacia.terrain.terraindata` assets from `AVAL` bytes.
pub struct TerrainDataLoader;

impl TerrainDataLoader {
    /// Decode and validate a baked `AVAL` payload into [`StoredTerrainData`].
    pub fn decode_stored(bytes: &[u8]) -> Result<StoredTerrainData, AssetError> {
        let value =
            acacia_binary::binary_value::decode(bytes).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let stored: StoredTerrainData =
            acacia_binary::from_value(value).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        validate_stored_terrain_data(&stored).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        Ok(stored)
    }

    /// Construct [`TerrainData`] from a validated [`StoredTerrainData`].
    pub fn from_stored(stored: StoredTerrainData) -> Result<TerrainData, AssetError> {
        validate_stored_terrain_data(&stored).map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let header = stored.terrain;
        let physics = stored.physics;
        let layers = stored
            .layers
            .into_iter()
            .map(|layer| TerrainLayer {
                name: layer.name,
                albedo: Handle::<Texture>::new(layer.albedo),
                normal: layer.normal.map(Handle::<Texture>::new),
                roughness: layer.roughness,
                roughness_map: layer.roughness_map.map(Handle::<Texture>::new),
                tiling: Vec2::new(layer.tiling[0], layer.tiling[1]),
                height_scale: layer.height_scale,
                height_map: layer.height_map.map(Handle::<Texture>::new),
            })
            .collect();
        let tiles = stored
            .tiles
            .into_iter()
            .map(|entry| (entry.coord, entry.tile))
            .collect::<BTreeMap<_, _>>();
        Ok(TerrainData {
            grid_size: UVec2::new(header.grid_size[0], header.grid_size[1]),
            tile_world_size: header.tile_world_size,
            height_range: (header.height_range[0], header.height_range[1]),
            heightmap_resolution: header.heightmap_resolution,
            splatmap_resolution: header.splatmap_resolution,
            layers,
            heightmap_format: header.heightmap_format,
            collision_resolution: header.collision_resolution,
            friction: physics.friction,
            restitution: physics.restitution,
            collision_filter: physics.collision_filter,
            tiles,
        })
    }
}

impl AssetLoader for TerrainDataLoader {
    type Asset = TerrainData;

    fn load(&self, bytes: &[u8], _ctx: &mut LoadContext) -> Result<TerrainData, AssetError> {
        let stored = Self::decode_stored(bytes)?;
        Self::from_stored(stored)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}
