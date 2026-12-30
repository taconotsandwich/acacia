use std::sync::Arc;

use acacia_ecs::Component;

use crate::tilemap::{Tilemap2D, TilemapChunkDependencies};
use crate::tileset::Tileset2D;

/// What a tilemap's collider children were built from. A clone leaves it off,
/// so the copy generates its own children.
#[derive(Debug, Clone, Component)]
#[component(clone = skip)]
pub struct TilemapColliderState {
    tilemap_revision: u64,
    dependencies: TilemapChunkDependencies,
}

impl TilemapColliderState {
    /// The state of children built from `tilemap` as it is now.
    pub(super) fn new(tilemap: &Tilemap2D, tileset: Arc<Tileset2D>, ppu: f32) -> Self {
        Self {
            tilemap_revision: tilemap.content_revision(),
            dependencies: TilemapChunkDependencies::new(tilemap, tileset, ppu),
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
