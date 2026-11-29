//! The shape profiles the World View's terrains name, loaded and counted
//! until they load.

use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_editor_host::viewport_contract::ViewportDebugStats;
use acacia_editor_host::world_view::extensions::{
    WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider,
};
use acacia_loader::AssetServer;
use acacia_terrain::terrain2d::{ShapeProfile, Terrain2D};

fn shape_profile_refs(world: &World) -> HashSet<AssetId> {
    let mut profiles = HashSet::new();
    world.for_each_instance::<Terrain2D>(IncludeInactive, |_, terrain| {
        let id = terrain.profile.id();
        if id != AssetId::NIL {
            profiles.insert(id);
        }
    });
    profiles
}

/// Loads the shape profiles the world's Terrain2Ds name, and counts them
/// until they load: all of them are missing while the world has no asset
/// server.
struct ShapeProfileAssets;

impl WorldViewExtension for ShapeProfileAssets {
    fn preload_assets(&self, world: &World) {
        if let Some(server) = world.get_resource::<AssetServer>() {
            for id in shape_profile_refs(world) {
                server.load::<ShapeProfile>(id);
            }
        }
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        let profiles = shape_profile_refs(world);
        let mut status = WorldViewAssetStatus {
            shape_profiles: profiles.len(),
            ..Default::default()
        };
        match world.get_resource::<AssetServer>() {
            Some(server) => status.count_handles::<ShapeProfile>(&server, &profiles),
            None => status.missing += profiles.len(),
        }
        status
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
