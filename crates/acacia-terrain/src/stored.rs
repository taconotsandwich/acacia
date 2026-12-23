//! Strict v1 TOML descriptor types for terrain directory assets.
//!
//! A terrain asset is a `*.acaciadata/` directory containing a
//! `terrain.toml` descriptor, `tiles/*.terrain-tile` payloads, and any
//! referenced layer textures. Texture references are relative paths that
//! the directory loader resolves to stable asset ids.

use serde::{Deserialize, Serialize};

use acacia_core::HeightmapFormat;
use acacia_ecs::CollisionFilter;

/// Top-level `terrain.toml` document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTerrainData {
    /// Required `[terrain]` section.
    pub terrain: StoredTerrainHeader,
    /// Required `[[layers]]` array. Use `layers = []` for no layers.
    pub layers: Vec<StoredTerrainLayer>,
    /// Required `[physics]` section.
    pub physics: StoredPhysicsSection,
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

/// One `[[layers]]` entry with texture paths relative to the directory.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTerrainLayer {
    /// Human-readable layer name.
    pub name: String,
    /// Base-colour texture path.
    pub albedo: String,
    /// Optional tangent-space normal texture path.
    pub normal: Option<String>,
    /// Constant roughness when `roughness_map` is absent.
    pub roughness: f32,
    /// Optional roughness texture path.
    pub roughness_map: Option<String>,
    /// `[tile_x, tile_y]` UV tiling scale.
    pub tiling: [f32; 2],
    /// Height-weighted blend bias in `[0, 1]`.
    pub height_scale: f32,
    /// Optional height texture path.
    pub height_map: Option<String>,
}
