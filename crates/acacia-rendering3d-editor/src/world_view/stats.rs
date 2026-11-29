use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider,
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

const STATS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-rendering3d",
    order: 40,
    create: || Box::new(StatsExtension),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(STATS);
}
