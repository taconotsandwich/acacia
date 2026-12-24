//! The clips the World View's 2D animators play, counted until they load.

use acacia_ecs::World;

use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider, collect_world_view_asset_ids,
    preload_world_view_assets, single_world_view_asset_status,
};

/// Loads the clips the world's SpriteAnimators play, and counts them until they
/// load.
struct AnimationClipAssets;

impl WorldViewExtension for AnimationClipAssets {
    fn preload_assets(&self, world: &World) {
        preload_world_view_assets::<acacia_animation2d::SpriteAnimationClip>(
            world,
            collect_world_view_asset_ids::<acacia_animation2d::SpriteAnimator>(world, |animator| {
                acacia_animation2d::engine::animator_animation(animator).id()
            }),
        );
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        single_world_view_asset_status::<acacia_animation2d::SpriteAnimator, acacia_animation2d::SpriteAnimationClip>(
            world,
            |animator| acacia_animation2d::engine::animator_animation(animator).id(),
            |status, count| status.anim_clips = count,
        )
    }

    fn startup_stats(&self, world: &World, stats: &mut ViewportDebugStats) {
        self.asset_status(world).add_to_startup_stats(stats);
    }
}

const ANIMATION_CLIP_ASSETS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-animation2d",
    order: 30,
    create: || Box::new(AnimationClipAssets),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(ANIMATION_CLIP_ASSETS);
}
