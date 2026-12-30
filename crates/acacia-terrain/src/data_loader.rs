//! Runtime [`AssetLoader`] for baked `acacia.terrain.terraindata` payloads.
//!
//! Decodes `AVAL` bytes produced by `TerrainDataImporter`, validates header,
//! physics, layer and tile invariants, and registers only layer texture asset
//! ids on [`LoadContext`] so streaming loads tiles on demand rather than up
//! front.

use std::collections::{BTreeMap, HashSet};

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
            tile_path_prefix: String::new(),
        })
    }
}

impl AssetLoader for TerrainDataLoader {
    type Asset = TerrainData;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<TerrainData, AssetError> {
        let stored = Self::decode_stored(bytes)?;
        let data = Self::from_stored(stored)?;
        let mut seen = HashSet::new();
        for texture_id in data.layer_texture_ids() {
            if seen.insert(texture_id) {
                ctx.add_dependency(texture_id);
            }
        }
        Ok(data)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}
