#[cfg(any(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-tilemap3d"
))]
use acacia_core::AssetId;
#[cfg(any(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-tilemap3d"
))]
use acacia_ecs::IncludeInactive;
use acacia_ecs::World;
#[cfg(any(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-tilemap3d"
))]
use acacia_loader::AssetServer;
#[cfg(any(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-tilemap3d"
))]
use std::collections::HashSet;

use crate::world_view::extensions::{
    WORLD_VIEW_EXTENSIONS, WorldViewAssetStatus, WorldViewExtension, WorldViewExtensionProvider,
};

pub(super) fn preload_viewport_asset_handles(world: &World) {
    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    let _ = world;
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    {
        let refs = collect_viewport_asset_refs(world);
        let Some(server) = world.get_resource::<AssetServer>() else {
            return;
        };
        #[cfg(feature = "editor-package-acacia-terrain2d")]
        for id in refs.shape_profiles {
            server.load::<acacia_terrain::terrain2d::ShapeProfile>(id);
        }
        for id in refs.sprites {
            server.load::<acacia_render2d::Sprite>(id);
        }
        #[cfg(feature = "editor-package-acacia-animation2d")]
        {
            for id in refs.anim_clips {
                server.load::<acacia_animation2d::SpriteAnimationClip>(id);
            }
        }
        #[cfg(feature = "editor-package-acacia-tilemap")]
        {
            for id in refs.tilesets {
                server.load::<acacia_tilemap::Tileset>(id);
            }
            for id in refs.tile_data {
                server.load::<acacia_tilemap::TileData>(id);
            }
        }
    }
}

pub(super) fn viewport_asset_status(world: &World) -> WorldViewAssetStatus {
    let status = viewport_2d_asset_status(world);
    #[cfg(feature = "editor-package-acacia-tilemap3d")]
    let status = with_tilemap3d_asset_status(world, status);
    status
}

/// Count the tilesets and cell data the world's `Tilemap3D`s reference,
/// with the 2D ones: a capture waits for them like for any tile asset.
#[cfg(feature = "editor-package-acacia-tilemap3d")]
fn with_tilemap3d_asset_status(
    world: &World,
    mut status: WorldViewAssetStatus,
) -> WorldViewAssetStatus {
    use acacia_tilemap::tilemap3d::{TileData3D, Tilemap3D, Tileset3D};

    let mut tilesets = HashSet::new();
    let mut tile_data = HashSet::new();
    world.for_each_instance::<Tilemap3D>(IncludeInactive, |_, tilemap| {
        push_asset_id(&mut tilesets, tilemap.tileset().id());
        push_asset_id(&mut tile_data, tilemap.tile_data().id());
    });
    status.tilesets += tilesets.len();
    status.tile_data += tile_data.len();
    let Some(server) = world.get_resource::<AssetServer>() else {
        status.missing += tilesets.len() + tile_data.len();
        return status;
    };
    status.count_handles::<Tileset3D>(&server, &tilesets);
    status.count_handles::<TileData3D>(&server, &tile_data);
    status
}

fn viewport_2d_asset_status(world: &World) -> WorldViewAssetStatus {
    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    {
        let _ = world;
        WorldViewAssetStatus::default()
    }
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    {
        let refs = collect_viewport_asset_refs(world);
        let mut status = WorldViewAssetStatus {
            sprites: refs.sprites.len(),
            anim_clips: refs.anim_clips.len(),
            tilesets: refs.tilesets.len(),
            tile_data: refs.tile_data.len(),
            shape_profiles: refs.shape_profiles.len(),
            ..Default::default()
        };
        let Some(server) = world.get_resource::<AssetServer>() else {
            status.missing = status.sprites
                + status.anim_clips
                + status.tilesets
                + status.tile_data
                + status.shape_profiles;
            return status;
        };

        #[cfg(feature = "editor-package-acacia-terrain2d")]
        status.count_handles::<acacia_terrain::terrain2d::ShapeProfile>(
            &server,
            &refs.shape_profiles,
        );
        status.count_handles::<acacia_render2d::Sprite>(&server, &refs.sprites);
        #[cfg(feature = "editor-package-acacia-animation2d")]
        {
            status.count_handles::<acacia_animation2d::SpriteAnimationClip>(
                &server,
                &refs.anim_clips,
            );
        }
        #[cfg(feature = "editor-package-acacia-tilemap")]
        {
            status.count_handles::<acacia_tilemap::Tileset>(&server, &refs.tilesets);
            status.count_handles::<acacia_tilemap::TileData>(&server, &refs.tile_data);
        }
        status
    }
}

#[cfg(feature = "editor-package-acacia-rendering2d")]
#[derive(Default)]
struct ViewportAssetRefs {
    sprites: HashSet<AssetId>,
    anim_clips: HashSet<AssetId>,
    tilesets: HashSet<AssetId>,
    tile_data: HashSet<AssetId>,
    shape_profiles: HashSet<AssetId>,
}

#[cfg(feature = "editor-package-acacia-rendering2d")]
fn collect_viewport_asset_refs(world: &World) -> ViewportAssetRefs {
    let mut refs = ViewportAssetRefs::default();
    #[cfg(feature = "editor-package-acacia-terrain2d")]
    world.for_each_instance::<acacia_terrain::terrain2d::Terrain2D>(
        IncludeInactive,
        |_, terrain| {
            push_asset_id(&mut refs.shape_profiles, terrain.profile.id());
        },
    );
    world.for_each_instance::<acacia_render2d::SpriteRenderer>(IncludeInactive, |_, renderer| {
        push_asset_id(&mut refs.sprites, renderer.sprite.id());
    });
    #[cfg(feature = "editor-package-acacia-animation2d")]
    {
        world.for_each_instance::<acacia_animation2d::Animator2D>(
            IncludeInactive,
            |_, animator| {
                push_asset_id(&mut refs.anim_clips, animator.animation().id());
            },
        );
    }
    #[cfg(feature = "editor-package-acacia-tilemap")]
    {
        world.for_each_instance::<acacia_tilemap::Tilemap2D>(IncludeInactive, |_, tilemap| {
            push_asset_id(&mut refs.tilesets, tilemap.tileset().id());
            push_asset_id(&mut refs.tile_data, tilemap.tile_data().id());
        });
    }
    refs
}

#[cfg(any(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-tilemap3d"
))]
fn push_asset_id(ids: &mut HashSet<AssetId>, id: AssetId) {
    if id != AssetId::NIL {
        ids.insert(id);
    }
}

struct AssetExtension;

impl WorldViewExtension for AssetExtension {
    fn preload_assets(&self, world: &World) {
        preload_viewport_asset_handles(world);
    }

    fn asset_status(&self, world: &World) -> WorldViewAssetStatus {
        viewport_asset_status(world)
    }
}

#[linkme::distributed_slice(WORLD_VIEW_EXTENSIONS)]
static ASSETS: WorldViewExtensionProvider = WorldViewExtensionProvider {
    package: "acacia-editor",
    order: 30,
    create: || Box::new(AssetExtension),
};
