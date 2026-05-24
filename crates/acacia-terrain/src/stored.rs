//! TOML descriptor types for terrain assets.
//!
//! The runtime [`crate::TerrainData`] and [`crate::TerrainLayer`] carry
//! [`acacia_loader::Handle`] fields, which are not `serde`-able. Per the
//! `acacia-tilemap` convention, the on-disk representation lives in
//! parallel `Stored*` structs that hold [`AssetId`] references. The
//! loader (see `loader.rs`) deserialises the stored form, records each
//! `AssetId` as a load dependency, then wraps the ids in typed handles
//! to produce the runtime form.
//!
//! Format mirrors spec the design notes section 9.2 ("terrain.toml").
//! Fields that match the spec table headings (`grid_size`,
//! `tile_world_size`, `height_range`, etc.) keep the same spelling so a
//! human authoring `terrain.toml` by hand can rely on the spec as
//! documentation.
//!
//! Authoring vs runtime form: the spec example writes asset references
//! as relative paths (e.g. `albedo = "layers/grass_albedo.png"`); this
//! crate's loader takes the post-import runtime form where each
//! reference is already an [`AssetId`]. The path-resolving importer
//! that turns `.acacia-terrain/terrain.toml` into the runtime cache is
//! its own slice — same split `acacia-tilemap` uses between its
//! authoring `.tileset` (paths) and runtime `.tileset` cache (ids).
//!
//! Every struct opts into `#[serde(deny_unknown_fields)]` so that a
//! typo in a `terrain.toml` (e.g. `albeo` instead of `albedo`) surfaces
//! as a deserialise error instead of silently zeroing the field.

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::data::HeightmapFormat;

/// Top-level `terrain.toml` document.
///
/// The spec writes this as two tables (`[terrain]` and `[[layers]]`). To
/// keep the `serde` mapping straightforward, [`StoredTerrainData`]
/// inlines the `[terrain]` fields at the top level and holds layers in
/// a `layers` array.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTerrainData {
    /// `[terrain]` section flattened to the document root.
    pub terrain: StoredTerrainHeader,
    /// `[[layers]]` table array. Up to
    /// [`crate::data::TerrainData::MAX_LAYERS`] entries.
    #[serde(default)]
    pub layers: Vec<StoredTerrainLayer>,
}

/// Contents of the spec's `[terrain]` TOML table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTerrainHeader {
    /// `[grid_x, grid_y]` — number of tiles along each axis.
    pub grid_size: [u32; 2],
    /// World-space length of one tile edge in metres.
    pub tile_world_size: f32,
    /// `[min, max]` heightmap value range used by the
    /// [`HeightmapFormat::R16Unorm`] mapping.
    pub height_range: [f32; 2],
    /// Vertices per tile edge for the heightmap.
    pub heightmap_resolution: u32,
    /// Wire format used for the heightmap blob.
    pub heightmap_format: HeightmapFormat,
    /// Vertices per tile edge for the splatmap.
    pub splatmap_resolution: u32,
    /// Vertices per tile edge for the Rapier heightfield collider.
    /// `0` (the default) means "auto" — the physics layer resolves
    /// it to `heightmap_resolution / 2` per spec §7. Older terrain
    /// TOMLs that predate this field deserialise without touching it
    /// thanks to `#[serde(default)]`.
    #[serde(default)]
    pub collision_resolution: u32,
}

/// Contents of one `[[layers]]` entry.
///
/// Texture references use [`AssetId`] rather than file paths so the
/// import pipeline has already resolved them by the time the loader
/// runs. This matches `acacia-tilemap`'s `StoredTileset` convention.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredTerrainLayer {
    /// Human-readable identifier shown in the editor inspector.
    pub name: String,
    /// Asset id for the base colour texture.
    pub albedo: AssetId,
    /// Optional asset id for the tangent-space normal map.
    #[serde(default)]
    pub normal: Option<AssetId>,
    /// Default roughness, used when [`roughness_map`] is absent.
    ///
    /// [`roughness_map`]: StoredTerrainLayer::roughness_map
    pub roughness: f32,
    /// Optional per-texel roughness map.
    #[serde(default)]
    pub roughness_map: Option<AssetId>,
    /// `[tile_x, tile_y]` UV tiling scale in world units per repeat.
    pub tiling: [f32; 2],
    /// Height bias for the height-weighted splat blend, in `[0.0, 1.0]`.
    pub height_scale: f32,
    /// Optional per-texel height map (e.g. cracks in rock).
    #[serde(default)]
    pub height_map: Option<AssetId>,
}
