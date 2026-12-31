//! The tilesets and cell data the World View's tilemaps name, loaded and
//! counted until they load.

use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider, preload_world_view_assets,
    push_world_view_asset_id,
};
use acacia_tilemap::{TileData2D, Tilemap2D, TilemapAnimator, Tileset2D};

fn tile_refs(world: &World) -> (HashSet<AssetId>, HashSet<AssetId>) {
    let mut tilesets = HashSet::new();
    let mut tile_data = HashSet::new();
    world.for_each_instance::<Tilemap2D>(IncludeInactive, |_, tilemap| {
        push_world_view_asset_id(&mut tilesets, tilemap.tileset().id());
        push_world_view_asset_id(&mut tile_data, tilemap.tile_data().id());
    });
    (tilesets, tile_data)
}

/// Loads the tilesets and cell data the world's Tilemap2Ds name, and counts
/// them until they load: all of them are missing while the world has no
/// asset server.
struct TileAssets;

impl WorldViewExtension for TileAssets {
    fn preload_assets(&self, world: &World) {
        let (tilesets, tile_data) = tile_refs(world);
        preload_world_view_assets::<Tileset2D>(world, tilesets);
        preload_world_view_assets::<TileData2D>(world, tile_data);
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        let (tilesets, tile_data) = tile_refs(world);
        let mut status = WorldViewAssetStatus {
            tilesets: tilesets.len(),
            tile_data: tile_data.len(),
            ..Default::default()
        };
        status.count_handles_or_missing::<Tileset2D>(world, &tilesets);
        status.count_handles_or_missing::<TileData2D>(world, &tile_data);
        status
    }

    /// Tile playback runs on from frame to frame, so only a load restarts it.
    fn start_over(&self, world: &mut World) -> bool {
        let mut animated = false;
        world.for_each_instance::<TilemapAnimator>(IncludeInactive, |_, _| animated = true);
        !animated
    }

    fn startup_stats(&self, world: &World, stats: &mut ViewportDebugStats) {
        self.asset_status(world).add_to_startup_stats(stats);
    }
}

const TILE_ASSETS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-tilemap",
    order: 30,
    create: || Box::new(TileAssets),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TILE_ASSETS);
}

#[cfg(test)]
#[path = "../tests/world_view/assets.rs"]
mod tests;
