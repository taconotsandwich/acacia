//! The tilesets and cell data the World View's tilemaps name, loaded and
//! counted until they load.

use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider,
};
use acacia_loader::AssetServer;
use acacia_tilemap::{TileData, Tilemap2D, Tileset};

fn tile_refs(world: &World) -> (HashSet<AssetId>, HashSet<AssetId>) {
    let mut tilesets = HashSet::new();
    let mut tile_data = HashSet::new();
    world.for_each_instance::<Tilemap2D>(IncludeInactive, |_, tilemap| {
        for (ids, id) in [
            (&mut tilesets, tilemap.tileset().id()),
            (&mut tile_data, tilemap.tile_data().id()),
        ] {
            if id != AssetId::NIL {
                ids.insert(id);
            }
        }
    });
    (tilesets, tile_data)
}

/// Loads the tilesets and cell data the world's Tilemap2Ds name, and counts
/// them until they load: all of them are missing while the world has no
/// asset server.
struct TileAssets;

impl WorldViewExtension for TileAssets {
    fn preload_assets(&self, world: &World) {
        if let Some(server) = world.get_resource::<AssetServer>() {
            let (tilesets, tile_data) = tile_refs(world);
            for id in tilesets {
                server.load::<Tileset>(id);
            }
            for id in tile_data {
                server.load::<TileData>(id);
            }
        }
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        let (tilesets, tile_data) = tile_refs(world);
        let mut status = WorldViewAssetStatus {
            tilesets: tilesets.len(),
            tile_data: tile_data.len(),
            ..Default::default()
        };
        match world.get_resource::<AssetServer>() {
            Some(server) => {
                status.count_handles::<Tileset>(&server, &tilesets);
                status.count_handles::<TileData>(&server, &tile_data);
            }
            None => status.missing += tilesets.len() + tile_data.len(),
        }
        status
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
