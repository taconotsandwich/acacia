//! Terrain asset and per-tile binary payload types.
//!
//! [`TerrainData`] describes the whole terrain (grid size, tile size,
//! layers, height range, formats, and authored tile asset ids).
//! [`TerrainTileData`] is the per-tile binary payload streamed from disk:
//! a raw heightmap blob, up to four splatmaps, a [`crate::HoleMask`], and
//! the detail-density bytes consumed by the future foliage system.

use std::collections::BTreeMap;

use acacia_core::{Asset, AssetId, HeightmapFormat, Resource};
use acacia_ecs::CollisionFilter;
use glam::UVec2;
use serde::Deserialize;
#[cfg(any(feature = "authoring", test))]
use serde::Serialize;

use crate::hole_mask::HoleMask;
use crate::layer::TerrainLayer;

/// Authoring-time description of a whole terrain.
///
/// A terrain is a rectangular `grid_size` array of tiles,
/// each `tile_world_size` metres on a side. The heightmap resolution is
/// expressed as vertices per tile edge (typically a power-of-two plus
/// one, e.g. 129/257/513/1025) so adjacent tiles share their edge
/// vertices and normals stay continuous across tile boundaries.
///
/// `Serialize`/`Deserialize` are omitted: [`TerrainLayer`] carries
/// non-serde [`acacia_loader::Handle`] fields. [`crate::StoredTerrainData`]
/// carries the baked `AVAL` form decoded by [`crate::TerrainDataLoader`].
#[derive(Debug, Clone)]
pub struct TerrainData {
    /// Number of tiles along each axis (e.g. `(4, 4)`).
    pub(crate) grid_size: UVec2,
    /// World-space length of one tile edge in metres (e.g. 256.0).
    pub(crate) tile_world_size: f32,
    /// `(min_height, max_height)` clamp for the [`HeightmapFormat::R16Unorm`]
    /// mapping. Ignored when [`heightmap_format`] is
    /// [`HeightmapFormat::R32Float`].
    pub(crate) height_range: (f32, f32),
    /// Vertices per tile edge for the heightmap (e.g. 513). Includes the
    /// `+1` edge overlap with the neighbouring tile.
    pub(crate) heightmap_resolution: u32,
    /// Vertices per tile edge for the splatmap (may differ from
    /// [`heightmap_resolution`]).
    pub(crate) splatmap_resolution: u32,
    /// Up to 16 material layers blended via the splatmaps. Validated by
    /// the loader.
    pub(crate) layers: Vec<TerrainLayer>,
    /// Wire format used for the heightmap blob.
    pub(crate) heightmap_format: HeightmapFormat,
    /// Vertices per tile edge for the Rapier heightfield collider.
    /// `0` means "auto" — the physics layer resolves it to
    /// `heightmap_resolution / 2`.
    pub(crate) collision_resolution: u32,
    /// Per-terrain friction coefficient written onto the
    /// [`acacia_physics3d::Collider3D`] component when the
    /// streaming/physics sync system inserts the collider. Default `1.0`.
    pub(crate) friction: f32,
    /// Per-terrain restitution (bounciness) coefficient. Default `0.0`.
    pub(crate) restitution: f32,
    /// Collision filter copied onto each terrain tile collider.
    pub(crate) collision_filter: CollisionFilter,
    /// Authored tile assets keyed by `[x, y]` grid coordinate. Cells absent
    /// from this map are intentionally empty (sparse or procedural terrain).
    pub(crate) tiles: BTreeMap<[u32; 2], AssetId>,
    #[cfg_attr(
        not(feature = "authoring"),
        expect(dead_code, reason = "read by authoring persistence")
    )]
    pub(crate) tile_path_prefix: String,
}

impl TerrainData {
    /// Return the baked `.terrain-tile` [`AssetId`] listed for grid cell
    /// `coord`, or `None` when the terrain leaves that cell empty.
    pub(crate) fn tile_asset_id(&self, coord: UVec2) -> Option<AssetId> {
        self.tiles.get(&coord.to_array()).copied()
    }

    /// Every non-nil texture [`AssetId`] referenced by `self.layers`, in layer
    /// order.
    pub(crate) fn layer_texture_ids(&self) -> Vec<AssetId> {
        let mut ids = Vec::new();
        for layer in &self.layers {
            for id in [
                Some(layer.albedo.id()),
                layer.normal.as_ref().map(acacia_loader::Handle::id),
                layer.roughness_map.as_ref().map(acacia_loader::Handle::id),
                layer.height_map.as_ref().map(acacia_loader::Handle::id),
            ]
            .into_iter()
            .flatten()
            {
                if id != AssetId::NIL {
                    ids.push(id);
                }
            }
        }
        ids
    }

    /// Heightmap blob length in bytes for one tile given the current
    /// resolution and format.
    pub(crate) fn heightmap_blob_len(&self) -> usize {
        let texels = (self.heightmap_resolution as usize).saturating_mul(self.heightmap_resolution as usize);
        texels.saturating_mul(self.heightmap_format.bytes_per_texel())
    }

    /// Splatmap blob length in bytes for one splatmap on one tile (always RGBA8).
    pub(crate) fn splatmap_blob_len(&self) -> usize {
        let texels = (self.splatmap_resolution as usize).saturating_mul(self.splatmap_resolution as usize);
        texels.saturating_mul(4)
    }
}

impl Resource for TerrainData {}
impl Asset for TerrainData {
    const TYPE_NAME: &'static str = "acacia.terrain.terraindata";
}

/// Per-tile binary payload loaded by the streaming system.
///
/// The heightmap, splatmap, and detail-density blobs stay as raw byte
/// vectors so the loader can shovel them straight onto the GPU without
/// an intermediate conversion.
///
/// `heightmap_mips` carries the complete precomputed mip chain after base
/// level 0. `normal_map` carries baked per-vertex world-space normals.
/// Both are mandatory in encoded assets; programmatic authoring code may
/// construct them empty only until `rebuild_derived_tile_data` runs.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[cfg_attr(any(feature = "authoring", test), derive(Serialize))]
#[serde(try_from = "crate::tile_loader::payload::RawTileData")]
#[cfg_attr(
    any(feature = "authoring", test),
    serde(into = "crate::tile_loader::payload::RawTileData")
)]
pub struct TerrainTileData {
    /// Tile grid coordinate (column, row) into the parent terrain.
    pub(crate) coord: UVec2,
    /// Raw heightmap bytes (mip level 0). Interpretation depends on the
    /// parent [`TerrainData::heightmap_format`].
    pub(crate) heightmap: Vec<u8>,
    /// Precomputed heightmap mip levels (level 1, 2, ...).
    pub(crate) heightmap_mips: Vec<Vec<u8>>,
    /// 0..=4 splatmaps, each RGBA8 of length `splatmap_blob_len`.
    pub(crate) splatmaps: Vec<Vec<u8>>,
    /// Per-vertex hole flags.
    pub(crate) hole_mask: HoleMask,
    /// Per-vertex R8 density used by the future foliage system.
    pub(crate) detail_density: Vec<u8>,
    /// Precomputed per-vertex world-space normal map.
    pub(crate) normal_map: Vec<u8>,
}

impl Resource for TerrainTileData {}
impl Asset for TerrainTileData {
    const TYPE_NAME: &'static str = "acacia.terrain.tiledata";
}

#[cfg(test)]
#[path = "tests/data/mod.rs"]
mod tests;
