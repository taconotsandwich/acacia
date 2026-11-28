//! The assets the World View's 2D and tile packages load, counted until
//! they load.

use std::collections::HashSet;

use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_loader::AssetServer;

use crate::viewport_contract::ViewportDebugStats;
use crate::world_view::extensions::{
    WORLD_VIEW_EXTENSIONS, WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider,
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

/// Loads the shape profiles the world's Terrain2Ds name, and counts them
/// until they load.
#[cfg(feature = "editor-package-acacia-terrain2d")]
struct ShapeProfileAssets;

#[cfg(feature = "editor-package-acacia-terrain2d")]
fn shape_profile_refs(world: &World) -> HashSet<AssetId> {
    let mut profiles = HashSet::new();
    world.for_each_instance::<acacia_terrain::terrain2d::Terrain2D>(
        IncludeInactive,
        |_, terrain| push_asset_id(&mut profiles, terrain.profile.id()),
    );
    profiles
}

#[cfg(feature = "editor-package-acacia-terrain2d")]
impl WorldViewExtension for ShapeProfileAssets {
    fn preload_assets(&self, world: &World) {
        if let Some(server) = world.get_resource::<AssetServer>() {
            for id in shape_profile_refs(world) {
                server.load::<acacia_terrain::terrain2d::ShapeProfile>(id);
            }
        }
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        let profiles = shape_profile_refs(world);
        let mut status = WorldViewAssetStatus {
            shape_profiles: profiles.len(),
            ..Default::default()
        };
        count_assets::<acacia_terrain::terrain2d::ShapeProfile>(world, &profiles, &mut status);
        status
    }

    fn startup_stats(&self, world: &World, stats: &mut ViewportDebugStats) {
        self.asset_status(world).add_to_startup_stats(stats);
    }
}

#[cfg(feature = "editor-package-acacia-terrain2d")]
#[linkme::distributed_slice(WORLD_VIEW_EXTENSIONS)]
static SHAPE_PROFILE_ASSETS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-terrain2d",
    order: 30,
    create: || Box::new(ShapeProfileAssets),
};

/// Loads the clips the world's Animator2Ds play, and counts them until they
/// load.
#[cfg(feature = "editor-package-acacia-animation2d")]
struct AnimationClipAssets;

#[cfg(feature = "editor-package-acacia-animation2d")]
fn animation_clip_refs(world: &World) -> HashSet<AssetId> {
    let mut clips = HashSet::new();
    world.for_each_instance::<acacia_animation2d::Animator2D>(IncludeInactive, |_, animator| {
        push_asset_id(&mut clips, animator.animation().id());
    });
    clips
}

#[cfg(feature = "editor-package-acacia-animation2d")]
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

#[cfg(feature = "editor-package-acacia-animation2d")]
#[linkme::distributed_slice(WORLD_VIEW_EXTENSIONS)]
static ANIMATION_CLIP_ASSETS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-animation2d",
    order: 30,
    create: || Box::new(AnimationClipAssets),
};

/// Loads the tilesets and cell data the world's Tilemap2Ds name, and counts
/// them until they load.
#[cfg(feature = "editor-package-acacia-tilemap")]
struct TileAssets;

#[cfg(feature = "editor-package-acacia-tilemap")]
fn tile_refs(world: &World) -> (HashSet<AssetId>, HashSet<AssetId>) {
    let mut tilesets = HashSet::new();
    let mut tile_data = HashSet::new();
    world.for_each_instance::<acacia_tilemap::Tilemap2D>(IncludeInactive, |_, tilemap| {
        push_asset_id(&mut tilesets, tilemap.tileset().id());
        push_asset_id(&mut tile_data, tilemap.tile_data().id());
    });
    (tilesets, tile_data)
}

#[cfg(feature = "editor-package-acacia-tilemap")]
impl WorldViewExtension for TileAssets {
    fn preload_assets(&self, world: &World) {
        if let Some(server) = world.get_resource::<AssetServer>() {
            let (tilesets, tile_data) = tile_refs(world);
            for id in tilesets {
                server.load::<acacia_tilemap::Tileset>(id);
            }
            for id in tile_data {
                server.load::<acacia_tilemap::TileData>(id);
            }
        }
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        let (tilesets, tile_data) = tile_refs(world);
        let mut status = WorldViewAssetStatus {
            tilesets: tilesets.len(),
            tile_data: tile_data.len(),
            ..Default::default()
        };
        count_assets::<acacia_tilemap::Tileset>(world, &tilesets, &mut status);
        count_assets::<acacia_tilemap::TileData>(world, &tile_data, &mut status);
        status
    }

    fn startup_stats(&self, world: &World, stats: &mut ViewportDebugStats) {
        self.asset_status(world).add_to_startup_stats(stats);
    }
}

#[cfg(feature = "editor-package-acacia-tilemap")]
#[linkme::distributed_slice(WORLD_VIEW_EXTENSIONS)]
static TILE_ASSETS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-tilemap",
    order: 30,
    create: || Box::new(TileAssets),
};

/// Counts the tilesets and cell data the world's `Tilemap3D`s reference: a
/// capture waits for them like for any tile asset.
#[cfg(feature = "editor-package-acacia-tilemap3d")]
struct Tile3dAssets;

#[cfg(feature = "editor-package-acacia-tilemap3d")]
impl WorldViewExtension for Tile3dAssets {
    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        use acacia_tilemap::tilemap3d::{TileData3D, Tilemap3D, Tileset3D};

        let mut tilesets = HashSet::new();
        let mut tile_data = HashSet::new();
        world.for_each_instance::<Tilemap3D>(IncludeInactive, |_, tilemap| {
            push_asset_id(&mut tilesets, tilemap.tileset().id());
            push_asset_id(&mut tile_data, tilemap.tile_data().id());
        });
        let mut status = WorldViewAssetStatus {
            tilesets: tilesets.len(),
            tile_data: tile_data.len(),
            ..Default::default()
        };
        count_assets::<Tileset3D>(world, &tilesets, &mut status);
        count_assets::<TileData3D>(world, &tile_data, &mut status);
        status
    }

    fn startup_stats(&self, world: &World, stats: &mut ViewportDebugStats) {
        self.asset_status(world).add_to_startup_stats(stats);
    }
}

#[cfg(feature = "editor-package-acacia-tilemap3d")]
#[linkme::distributed_slice(WORLD_VIEW_EXTENSIONS)]
static TILE_3D_ASSETS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-tilemap3d",
    order: 30,
    create: || Box::new(Tile3dAssets),
};
