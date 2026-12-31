//! A terrain's sampleable surface, gathered from its node and tile children.

use std::ops::Deref;
use std::sync::Arc;

use glam::{UVec2, Vec2, Vec3};

use super::{
    TerrainRaycastHit, TileSampleData, TileSplatSample, is_hole_at_world_xz, raycast_terrain,
    try_sample_normal_world_xz_multitile, try_sample_splat_world_xz, try_sample_terrain_height_world_xz,
};
use crate::{MAX_LAYERS, Terrain3D, TerrainData, TerrainTile, TerrainTileData, TileState};

/// The surface of one terrain: the frame its `Terrain3D` caches, its loaded
/// `TerrainData`, and the data of every `Active` tile among its children.
///
/// The C ABI and the Rust script calls both gather one from a terrain node and
/// its `TerrainTile` children and sample through it, so the two languages
/// answer every query alike. Positions are in world space.
#[derive(Debug, Clone)]
pub struct TerrainSurface {
    grid_size: UVec2,
    tile_world_size: f32,
    world_origin_xz: Vec2,
    data: Arc<TerrainData>,
    tiles: Vec<(UVec2, Arc<TerrainTileData>)>,
}

impl TerrainSurface {
    /// The surface of `terrain` over `tiles`, its tile children, or `None`
    /// before its `TerrainData` loads. A tile that is not `Active` or whose
    /// data has not loaded is left out.
    pub fn new<T: Deref<Target = TerrainTile>>(
        terrain: &Terrain3D,
        tiles: impl IntoIterator<Item = T>,
    ) -> Option<Self> {
        let data = terrain.terrain_data.get()?;
        let tiles = tiles
            .into_iter()
            .filter(|tile| tile.state == TileState::Active)
            .filter_map(|tile| Some((tile.coord, tile.tile_data.as_ref()?.get()?)))
            .collect();
        Some(Self {
            grid_size: terrain.grid_size,
            tile_world_size: terrain.tile_world_size,
            world_origin_xz: terrain.world_origin_xz,
            data,
            tiles,
        })
    }

    /// The height at `position`'s XZ, or `None` off the terrain, on a hole or
    /// over a tile that is not resident.
    pub fn height(&self, position: Vec3) -> Option<f32> {
        try_sample_terrain_height_world_xz(
            self.grid_size,
            self.tile_world_size,
            self.data.height_range,
            self.local_xz(position),
            |coord| self.height_tile(coord),
        )
    }

    /// The surface normal at `position`'s XZ, or `None` where
    /// [`height`](Self::height) has none.
    pub fn normal(&self, position: Vec3) -> Option<Vec3> {
        self.height(position)?;
        try_sample_normal_world_xz_multitile(
            self.grid_size,
            self.tile_world_size,
            self.data.height_range,
            self.local_xz(position),
            |coord| self.height_tile(coord),
        )
    }

    /// The splat weights at `position`'s XZ, one per terrain layer up to
    /// [`MAX_LAYERS`], or `None` where [`height`](Self::height) has none.
    pub fn splat(&self, position: Vec3) -> Option<Vec<f32>> {
        self.height(position)?;
        let weights =
            try_sample_splat_world_xz(self.grid_size, self.tile_world_size, self.local_xz(position), |coord| {
                let tile = self.tile(coord)?;
                Some(TileSplatSample {
                    chunks: &tile.splatmaps,
                    resolution: tile.hole_mask.resolution(),
                })
            })?;
        Some(weights[..self.data.layers.len().min(MAX_LAYERS)].to_vec())
    }

    /// Whether the vertex nearest `position`'s XZ is a hole, or `None` off the
    /// terrain or over a tile that is not resident.
    pub fn is_hole(&self, position: Vec3) -> Option<bool> {
        is_hole_at_world_xz(self.grid_size, self.tile_world_size, self.local_xz(position), |coord| {
            let tile = self.tile(coord)?;
            Some(TileSampleData {
                heightmap: &tile.heightmap,
                format: self.data.heightmap_format,
                hole_mask: Some(&tile.hole_mask),
                resolution: tile.hole_mask.resolution(),
            })
        })
    }

    /// The first point the ray from `origin` along `direction` meets the
    /// surface within `max_distance`, walked in steps of `step_size`.
    pub fn raycast(
        &self,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        step_size: f32,
    ) -> Option<TerrainRaycastHit> {
        let (local_x, local_z) = self.local_xz(origin);
        let hit = raycast_terrain(
            self.grid_size,
            self.tile_world_size,
            self.data.height_range,
            Vec3::new(local_x, origin.y, local_z),
            direction,
            max_distance,
            step_size,
            |coord| self.height_tile(coord),
        )?;
        let position = Vec3::new(
            hit.position.x + self.world_origin_xz.x,
            hit.position.y,
            hit.position.z + self.world_origin_xz.y,
        );
        Some(TerrainRaycastHit { position, ..hit })
    }

    /// The spacing of two heightmap vertices, the step a raycast walks by
    /// default; `None` for a heightmap with fewer than two vertices per edge.
    pub fn vertex_spacing(&self) -> Option<f32> {
        let resolution = self.data.heightmap_resolution;
        (resolution > 1).then(|| self.tile_world_size / (resolution - 1) as f32)
    }

    fn local_xz(&self, position: Vec3) -> (f32, f32) {
        (position.x - self.world_origin_xz.x, position.z - self.world_origin_xz.y)
    }

    fn tile(&self, coord: UVec2) -> Option<&TerrainTileData> {
        self.tiles
            .iter()
            .find(|(tile_coord, _)| *tile_coord == coord)
            .map(|(_, tile)| &**tile)
    }

    fn height_tile(&self, coord: UVec2) -> Option<TileSampleData<'_>> {
        let tile = self.tile(coord)?;
        Some(TileSampleData {
            heightmap: &tile.heightmap,
            format: self.data.heightmap_format,
            hole_mask: Some(&tile.hole_mask),
            resolution: self.data.heightmap_resolution,
        })
    }
}
