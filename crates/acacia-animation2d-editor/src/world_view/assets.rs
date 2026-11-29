//! The clips the World View's 2D animators play, counted until they load.

use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_loader::AssetServer;

use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider,
};

/// Add `id` to `ids` unless it names no asset.
fn push_asset_id(ids: &mut HashSet<AssetId>, id: AssetId) {
    if id != AssetId::NIL {
        ids.insert(id);
    }
}

/// Count how the assets of type `A` that `ids` names load into `status`:
/// all of them are missing while the world has no asset server.
fn count_assets<A: acacia_core::Asset>(
    world: &World,
    ids: &HashSet<AssetId>,
    status: &mut WorldViewAssetStatus,
) {
    match world.get_resource::<AssetServer>() {
        Some(server) => status.count_handles::<A>(&server, ids),
        None => status.missing += ids.len(),
    }
}

/// Loads the clips the world's Animator2Ds play, and counts them until they
/// load.
struct AnimationClipAssets;

fn animation_clip_refs(world: &World) -> HashSet<AssetId> {
    let mut clips = HashSet::new();
    world.for_each_instance::<acacia_animation2d::Animator2D>(IncludeInactive, |_, animator| {
        push_asset_id(&mut clips, animator.animation().id());
    });
    clips
}

impl WorldViewExtension for AnimationClipAssets {
    fn preload_assets(&self, world: &World) {
        if let Some(server) = world.get_resource::<AssetServer>() {
            for id in animation_clip_refs(world) {
                server.load::<acacia_animation2d::SpriteAnimationClip>(id);
            }
        }
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        let clips = animation_clip_refs(world);
        let mut status = WorldViewAssetStatus {
            anim_clips: clips.len(),
            ..Default::default()
        };
        count_assets::<acacia_animation2d::SpriteAnimationClip>(world, &clips, &mut status);
        status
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
