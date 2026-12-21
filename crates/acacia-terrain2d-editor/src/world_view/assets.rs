//! The shape profiles the World View's terrains name, loaded and counted
//! until they load.

use acacia_ecs::World;
use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider, collect_world_view_asset_ids,
    preload_world_view_assets, single_world_view_asset_status,
};
use acacia_terrain::terrain2d::{ShapeProfile, Terrain2D};

/// Loads the shape profiles the world's Terrain2Ds name, and counts them
/// until they load: all of them are missing while the world has no asset
/// server.
struct ShapeProfileAssets;

impl WorldViewExtension for ShapeProfileAssets {
    fn preload_assets(&self, world: &World) {
        preload_world_view_assets::<ShapeProfile>(
            world,
            collect_world_view_asset_ids::<Terrain2D>(world, |terrain| terrain.profile().id()),
        );
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        single_world_view_asset_status::<Terrain2D, ShapeProfile>(
            world,
            |terrain| terrain.profile().id(),
            |status, count| status.shape_profiles = count,
        )
    }

    fn startup_stats(&self, world: &World, stats: &mut ViewportDebugStats) {
        self.asset_status(world).add_to_startup_stats(stats);
    }
}

const SHAPE_PROFILE_ASSETS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-terrain2d",
    order: 30,
    create: || Box::new(ShapeProfileAssets),
};

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(SHAPE_PROFILE_ASSETS);
}
