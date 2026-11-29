//! The sprites the World View's world names, loaded and counted until they
//! load.

use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider,
};
use acacia_loader::AssetServer;
use acacia_render2d::{Sprite, SpriteRenderer};

fn sprite_refs(world: &World) -> HashSet<AssetId> {
    let mut sprites = HashSet::new();
    world.for_each_instance::<SpriteRenderer>(IncludeInactive, |_, renderer| {
        let id = renderer.sprite.id();
        if id != AssetId::NIL {
            sprites.insert(id);
        }
    });
    sprites
}

/// Loads the sprites the world's SpriteRenderers draw, and counts them until
/// they load: all of them are missing while the world has no asset server.
struct SpriteAssets;

impl WorldViewExtension for SpriteAssets {
    fn preload_assets(&self, world: &World) {
        if let Some(server) = world.get_resource::<AssetServer>() {
            for id in sprite_refs(world) {
                server.load::<Sprite>(id);
            }
        }
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        let sprites = sprite_refs(world);
        let mut status = WorldViewAssetStatus {
            sprites: sprites.len(),
            ..Default::default()
        };
        match world.get_resource::<AssetServer>() {
            Some(server) => status.count_handles::<Sprite>(&server, &sprites),
            None => status.missing += sprites.len(),
        }
        status
    }

    fn startup_stats(&self, world: &World, stats: &mut ViewportDebugStats) {
        self.asset_status(world).add_to_startup_stats(stats);
    }
}

const SPRITE_ASSETS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-rendering2d",
    order: 30,
    create: || Box::new(SpriteAssets),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(SPRITE_ASSETS);
}
