//! The tilesets and cell data the World View's 3D tilemaps name, counted
//! until they load.

use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider,
};
use acacia_loader::AssetServer;
use acacia_tilemap::tilemap3d::{TileData3D, Tilemap3D, Tileset3D};

/// Counts the tilesets and cell data the world's `Tilemap3D`s reference: a
/// capture waits for them like for any tile asset. All of them are missing
/// while the world has no asset server.
struct Tile3dAssets;

impl WorldViewExtension for Tile3dAssets {
    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        let mut tilesets = HashSet::new();
        let mut tile_data = HashSet::new();
        world.for_each_instance::<Tilemap3D>(IncludeInactive, |_, tilemap| {
            for (ids, id) in [
                (&mut tilesets, tilemap.tileset().id()),
                (&mut tile_data, tilemap.tile_data().id()),
            ] {
                if id != AssetId::NIL {
                    ids.insert(id);
                }
            }
        });
        let mut status = WorldViewAssetStatus {
            tilesets: tilesets.len(),
            tile_data: tile_data.len(),
            ..Default::default()
        };
        match world.get_resource::<AssetServer>() {
            Some(server) => {
                status.count_handles::<Tileset3D>(&server, &tilesets);
                status.count_handles::<TileData3D>(&server, &tile_data);
            }
            None => status.missing += tilesets.len() + tile_data.len(),
        }
        status
    }

    fn startup_stats(&self, world: &World, stats: &mut ViewportDebugStats) {
        self.asset_status(world).add_to_startup_stats(stats);
    }
}

const TILE_3D_ASSETS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-tilemap3d",
    order: 30,
    create: || Box::new(Tile3dAssets),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(TILE_3D_ASSETS);
}
