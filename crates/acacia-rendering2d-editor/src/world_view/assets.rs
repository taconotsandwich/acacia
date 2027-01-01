//! The sprites the World View's world names, loaded and counted until they
//! load.

use acacia_core::engine::ToGlam;
use acacia_ecs::{IncludeInactive, World};
use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider, collect_world_view_asset_ids,
    preload_world_view_assets, single_world_view_asset_status,
};
use acacia_render2d::{ParallaxLayer, Sprite, SpriteRenderer};

/// Loads the sprites the world's SpriteRenderers draw, and counts them until
/// they load: all of them are missing while the world has no asset server.
struct SpriteAssets;

impl WorldViewExtension for SpriteAssets {
    fn preload_assets(&self, world: &World) {
        preload_world_view_assets::<Sprite>(
            world,
            collect_world_view_asset_ids::<SpriteRenderer>(world, |renderer| renderer.sprite().id()),
        );
    }

    fn components_edited_in_place(&self) -> &'static [&'static str] {
        &["acacia.render2d.SpriteRenderer"]
    }

    /// A layer that scrolls by itself runs on from frame to frame, so only a
    /// load restarts it.
    fn start_over(&self, world: &mut World) -> bool {
        let mut scrolls = false;
        world.for_each_instance::<ParallaxLayer>(IncludeInactive, |_, layer| {
            scrolls |= layer.autoscroll().to_glam() != glam::Vec2::ZERO;
        });
        !scrolls
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        single_world_view_asset_status::<SpriteRenderer, Sprite>(
            world,
            |renderer| renderer.sprite().id(),
            |status, count| status.sprites = count,
        )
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

#[cfg(test)]
#[path = "../tests/world_view/assets.rs"]
mod tests;
