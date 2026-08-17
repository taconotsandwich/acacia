use std::sync::Arc;

use acacia_core::AssetId;
use acacia_ecs::Component;
use glam::UVec2;

use crate::tilemap::{Projection, Tilemap2D};
use crate::tileset::Tileset;

#[derive(Debug, Clone)]
struct ColliderDependencies {
    tileset_id: AssetId,
    tileset: Arc<Tileset>,
    tile_size: UVec2,
    size: UVec2,
    projection: Projection,
    ppu_bits: u32,
}

impl ColliderDependencies {
    fn new(
        tileset_id: AssetId,
        tileset: Arc<Tileset>,
        size: UVec2,
        projection: Projection,
        ppu: f32,
    ) -> Self {
        Self {
            tileset_id,
            tile_size: tileset.tile_size,
            tileset,
            size,
            projection,
            ppu_bits: ppu.to_bits(),
        }
    }

    fn matches(&self, tilemap: &Tilemap2D, tileset: &Arc<Tileset>, ppu: f32) -> bool {
        self.tileset_id == tilemap.tileset().id()
            && Arc::ptr_eq(&self.tileset, tileset)
            && self.tile_size == tileset.tile_size
            && self.size == tilemap.size()
            && self.projection == tilemap.projection()
            && self.ppu_bits == ppu.to_bits()
    }
}

#[derive(Debug, Clone, Component)]
pub struct TilemapColliderState {
    tilemap_revision: u64,
    dependencies: ColliderDependencies,
}

impl TilemapColliderState {
    pub(super) fn new(
        tilemap_revision: u64,
        tileset_id: AssetId,
        tileset: Arc<Tileset>,
        size: UVec2,
        projection: Projection,
        ppu: f32,
    ) -> Self {
        Self {
            tilemap_revision,
            dependencies: ColliderDependencies::new(tileset_id, tileset, size, projection, ppu),
        }
    }

    pub fn tilemap_revision(&self) -> u64 {
        self.tilemap_revision
    }

    pub(super) fn dependencies_match(
        &self,
        tilemap: &Tilemap2D,
        tileset: &Arc<Tileset>,
        ppu: f32,
    ) -> bool {
        self.dependencies.matches(tilemap, tileset, ppu)
    }

    pub(super) fn is_current(&self, tilemap: &Tilemap2D, tileset: &Arc<Tileset>, ppu: f32) -> bool {
        self.tilemap_revision == tilemap.revision()
            && self.dependencies_match(tilemap, tileset, ppu)
    }
}

#[cfg(test)]
mod tests {
    use acacia_core::AssetId;
    use acacia_loader::Handle;
    use acacia_render2d::{Rect2, TextureAtlas};
    use glam::Vec2;

    use crate::tile_data::{TileCell, TileData};
    use crate::tileset::{TileCollision, TileDef};

    use super::*;

    fn loaded_tileset(collision: Option<TileCollision>) -> Handle<Tileset> {
        let handle = Handle::new(AssetId::new());
        handle.set_loading();
        handle.set_loaded(Tileset {
            atlas: Handle::<TextureAtlas>::new(AssetId::new()),
            tile_size: UVec2::splat(16),
            tiles: vec![TileDef {
                sprite_rect: Rect2::new(Vec2::ZERO, Vec2::splat(16.0)),
                anchor: None,
                collision,
                properties: Default::default(),
            }],
        });
        handle
    }

    fn tilemap(tileset: Handle<Tileset>) -> Tilemap2D {
        Tilemap2D::with_tiles(
            tileset,
            Handle::<TileData>::new(AssetId::new()),
            UVec2::ONE,
            0,
            0,
            vec![TileCell::new(0)],
        )
        .unwrap()
    }

    #[test]
    fn current_state_matches_without_scanning_tiles() {
        let handle = loaded_tileset(Some(TileCollision::Full));
        let map = tilemap(handle.clone());
        let loaded = handle.get().unwrap();
        let state = TilemapColliderState::new(
            map.revision(),
            handle.id(),
            loaded.clone(),
            map.size(),
            map.projection(),
            100.0,
        );

        assert!(state.is_current(&map, &loaded, 100.0));
        assert!(!state.is_current(&map, &loaded, 64.0));
    }

    #[test]
    fn tileset_reload_changes_asset_generation_identity() {
        let handle = loaded_tileset(Some(TileCollision::Full));
        let map = tilemap(handle.clone());
        let original = handle.get().unwrap();
        let state = TilemapColliderState::new(
            map.revision(),
            handle.id(),
            original,
            map.size(),
            map.projection(),
            100.0,
        );

        assert!(handle.reload_with(Tileset {
            atlas: Handle::<TextureAtlas>::new(AssetId::new()),
            tile_size: UVec2::splat(16),
            tiles: vec![TileDef::from_rect(Rect2::new(
                Vec2::ZERO,
                Vec2::splat(16.0),
            ))],
        }));
        let reloaded = handle.get().unwrap();

        assert!(!state.dependencies_match(&map, &reloaded, 100.0));
    }
}
