use crate::viewport_contract::ViewportDebugStats;
use crate::world_view::extensions::{
    WORLD_VIEW_EXTENSIONS, WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider,
};
use acacia_ecs::IncludeInactive;

#[cfg(feature = "editor-package-acacia-tilemap")]
#[path = "profiler/tiles.rs"]
mod tiles;

/// Counts the World View's 2D transforms, its fullscreen pipeline and how
/// the assets of its world load.
struct StatsExtension;

impl WorldViewExtension for StatsExtension {
    fn debug_stats(
        &self,
        world: &acacia_ecs::World,
        status: WorldViewAssetStatus,
        stats: &mut ViewportDebugStats,
    ) {
        let mut global_transforms_2d = 0;
        world.for_each_instance::<acacia_ecs::GlobalTransform2D>(IncludeInactive, |_, _| {
            global_transforms_2d += 1;
        });
        stats.global_transforms_2d = global_transforms_2d;
        stats.fullscreen_pipeline = world
            .get_resource::<acacia_post::FullscreenPipelineRes>()
            .is_some();
        stats.asset_preload_sprites = status.sprites;
        stats.asset_preload_anim_clips = status.anim_clips;
        stats.asset_preload_tilesets = status.tilesets;
        stats.asset_preload_tile_data = status.tile_data;
        stats.asset_loading = status.loading;
        stats.asset_failed = status.failed;
        stats.asset_missing = status.missing;
    }
}

#[linkme::distributed_slice(WORLD_VIEW_EXTENSIONS)]
static STATS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-editor",
    order: 40,
    create: || Box::new(StatsExtension),
};
