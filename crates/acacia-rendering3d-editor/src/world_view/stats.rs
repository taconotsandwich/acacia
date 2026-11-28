use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WORLD_VIEW_EXTENSIONS, WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider,
};

/// Reports whether the World View built its fullscreen pipeline.
struct StatsExtension;

impl WorldViewExtension for StatsExtension {
    fn debug_stats(
        &self,
        world: &acacia_ecs::World,
        _status: WorldViewAssetStatus,
        stats: &mut ViewportDebugStats,
    ) {
        stats.fullscreen_pipeline = world
            .get_resource::<acacia_post::FullscreenPipelineRes>()
            .is_some();
    }
}

#[linkme::distributed_slice(WORLD_VIEW_EXTENSIONS)]
static STATS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-rendering3d",
    order: 40,
    create: || Box::new(StatsExtension),
};
