use acacia_core::RectInt;
use std::sync::Arc;

use acacia_core::AssetId;
use acacia_ecs::Component;
use glam::UVec2;

use crate::tilemap::{Tilemap2D, TilemapProjection};
use crate::tileset::Tileset2D;

#[derive(Debug, Clone)]
struct ColliderDependencies {
    tileset_id: AssetId,
    tileset: Arc<Tileset2D>,
    tile_size: UVec2,
    bounds: RectInt,
    projection: TilemapProjection,
    ppu_bits: u32,
}

impl ColliderDependencies {
    fn new(
        tileset_id: AssetId,
        tileset: Arc<Tileset2D>,
        bounds: RectInt,
        projection: TilemapProjection,
        ppu: f32,
    ) -> Self {
        Self {
            tileset_id,
            tile_size: tileset.tile_size(),
            tileset,
            bounds,
            projection,
            ppu_bits: ppu.to_bits(),
        }
    }

    fn matches(&self, tilemap: &Tilemap2D, tileset: &Arc<Tileset2D>, ppu: f32) -> bool {
        self.tileset_id == tilemap.tileset().id()
            && Arc::ptr_eq(&self.tileset, tileset)
            && self.tile_size == tileset.tile_size()
            && self.bounds == tilemap.cell_bounds()
            && self.projection == tilemap.projection()
            && self.ppu_bits == ppu.to_bits()
    }
}

/// What a tilemap's collider children were built from. A clone leaves it off,
/// so the copy generates its own children.
#[derive(Debug, Clone, Component)]
#[component(clone = skip)]
pub struct TilemapColliderState {
    tilemap_revision: u64,
    dependencies: ColliderDependencies,
}

impl TilemapColliderState {
    pub(super) fn new(
        tilemap_revision: u64,
        tileset_id: AssetId,
        tileset: Arc<Tileset2D>,
        bounds: RectInt,
        projection: TilemapProjection,
        ppu: f32,
    ) -> Self {
        Self {
            tilemap_revision,
            dependencies: ColliderDependencies::new(tileset_id, tileset, bounds, projection, ppu),
        }
    }

    pub fn tilemap_revision(&self) -> u64 {
        self.tilemap_revision
    }

    pub(super) fn dependencies_match(&self, tilemap: &Tilemap2D, tileset: &Arc<Tileset2D>, ppu: f32) -> bool {
        self.dependencies.matches(tilemap, tileset, ppu)
    }

    pub(super) fn is_current(&self, tilemap: &Tilemap2D, tileset: &Arc<Tileset2D>, ppu: f32) -> bool {
        self.tilemap_revision == tilemap.content_revision() && self.dependencies_match(tilemap, tileset, ppu)
    }
}

#[cfg(test)]
#[path = "../tests/collision/dependencies/mod.rs"]
mod tests;
