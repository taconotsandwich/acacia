//! Sprite and skeletal 2D animation assets the World View preloads and counts
//! until they finish loading.

use std::collections::HashSet;

use acacia_animation2d::skeleton::{Skeleton2D, Skin2D};
use acacia_animation2d::tracks::AnimationClip2D;
use acacia_animation2d::{
    AnimationGraph2D, Animator2D, Montage2D, SkeletonRenderer, SpriteAnimationClip, SpriteAnimator,
};
use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider, collect_world_view_asset_ids,
    preload_world_view_assets,
};
use acacia_loader::AssetServer;
use acacia_render2d::Sprite;

/// Preloads and counts `SpriteAnimator` flipbook clips together with
/// `Animator2D` skeletons, skins, skeletal clips, graphs, montages, and their
/// referenced slot sprites.
struct AnimationClipAssets;

fn collect_skeletal_sprite_dependencies(
    world: &World,
    skeleton_ids: &[AssetId],
    skin_ids: &[AssetId],
) -> HashSet<AssetId> {
    let mut sprite_ids = HashSet::new();
    let Some(server) = world.get_resource::<AssetServer>() else {
        return sprite_ids;
    };
    for &skel_id in skeleton_ids {
        if let Some(skel) = server.get_handle::<Skeleton2D>(skel_id).and_then(|h| h.get()) {
            for &sp in acacia_animation2d::engine::skeleton_sprite_dependencies(&skel) {
                if sp != AssetId::NIL {
                    sprite_ids.insert(sp);
                }
            }
        }
    }
    for &skin_id in skin_ids {
        if let Some(skin) = server.get_handle::<Skin2D>(skin_id).and_then(|h| h.get()) {
            for &sp in acacia_animation2d::engine::skin_sprite_dependencies(&skin) {
                if sp != AssetId::NIL {
                    sprite_ids.insert(sp);
                }
            }
        }
    }
    sprite_ids
}

impl WorldViewExtension for AnimationClipAssets {
    fn preload_assets(&self, world: &World) {
        preload_world_view_assets::<SpriteAnimationClip>(
            world,
            collect_world_view_asset_ids::<SpriteAnimator>(world, |animator| {
                acacia_animation2d::engine::animator_animation(animator).id()
            }),
        );

        let (skeletons, skins, clips, graphs, montages) =
            acacia_animation2d::engine::collect_animator_2d_asset_ids(world);
        preload_world_view_assets::<Skeleton2D>(world, skeletons.iter().copied());
        preload_world_view_assets::<Skin2D>(world, skins.iter().copied());
        preload_world_view_assets::<AnimationClip2D>(world, clips);
        preload_world_view_assets::<AnimationGraph2D>(world, graphs);
        preload_world_view_assets::<Montage2D>(world, montages);
        let sprite_deps = collect_skeletal_sprite_dependencies(world, &skeletons, &skins);
        preload_world_view_assets::<Sprite>(world, sprite_deps);
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        let sprite_clips = collect_world_view_asset_ids::<SpriteAnimator>(world, |animator| {
            acacia_animation2d::engine::animator_animation(animator).id()
        });
        let (skeletons, skins, clips, graphs, montages) =
            acacia_animation2d::engine::collect_animator_2d_asset_ids(world);
        let skel_set: HashSet<AssetId> = skeletons.iter().copied().collect();
        let skin_set: HashSet<AssetId> = skins.iter().copied().collect();
        let clip_set: HashSet<AssetId> = clips.into_iter().collect();
        let graph_set: HashSet<AssetId> = graphs.into_iter().collect();
        let montage_set: HashSet<AssetId> = montages.into_iter().collect();
        let sprite_deps = collect_skeletal_sprite_dependencies(world, &skeletons, &skins);

        let mut status = WorldViewAssetStatus {
            sprites: sprite_deps.len(),
            anim_clips: sprite_clips.len()
                + skel_set.len()
                + skin_set.len()
                + clip_set.len()
                + graph_set.len()
                + montage_set.len(),
            ..WorldViewAssetStatus::default()
        };
        status.count_handles_or_missing::<SpriteAnimationClip>(world, &sprite_clips);
        status.count_handles_or_missing::<Skeleton2D>(world, &skel_set);
        status.count_handles_or_missing::<Skin2D>(world, &skin_set);
        status.count_handles_or_missing::<AnimationClip2D>(world, &clip_set);
        status.count_handles_or_missing::<AnimationGraph2D>(world, &graph_set);
        status.count_handles_or_missing::<Montage2D>(world, &montage_set);
        status.count_handles_or_missing::<Sprite>(world, &sprite_deps);
        status
    }

    /// Playback runs on from frame to frame, and a skeleton keeps the pose of
    /// the frame before, so only a load restarts them.
    fn start_over(&self, world: &mut World) -> bool {
        let mut animated = false;
        world.for_each_instance::<SpriteAnimator>(IncludeInactive, |_, _| animated = true);
        world.for_each_instance::<Animator2D>(IncludeInactive, |_, _| animated = true);
        world.for_each_instance::<SkeletonRenderer>(IncludeInactive, |_, _| animated = true);
        !animated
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

#[cfg(test)]
#[path = "../tests/world_view_assets.rs"]
mod tests;
