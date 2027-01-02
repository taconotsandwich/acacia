use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::Entity;
use acacia_ecs::Component;

use crate::tilemap::{Tilemap2D, TilemapChunkDependencies, TilemapCollisionChunk};
use crate::tileset::Tileset2D;

use super::geometry::ColliderSource;

/// A collider child and the tiles it was built from.
#[derive(Debug, Clone, Copy)]
pub(super) struct BuiltCollider {
    pub source: ColliderSource,
    pub entity: Entity,
}

/// What a tilemap's collider children were built from. A clone leaves it off,
/// so the copy generates its own children.
#[derive(Debug, Clone, Component)]
#[component(clone = skip)]
pub struct TilemapColliderState {
    tilemap_revision: u64,
    dependencies: TilemapChunkDependencies,
    /// The children of each chunk, in [`ColliderSource::order`].
    pub(super) children: HashMap<TilemapCollisionChunk, Vec<BuiltCollider>>,
}

impl TilemapColliderState {
    /// The state of a tilemap as it is now, before any child is recorded.
    pub(super) fn new(tilemap: &Tilemap2D, tileset: Arc<Tileset2D>, ppu: f32) -> Self {
        Self {
            tilemap_revision: tilemap.content_revision(),
            dependencies: TilemapChunkDependencies::new(tilemap, tileset, ppu),
            children: HashMap::new(),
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
