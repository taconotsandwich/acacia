use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_loader::AssetServer;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use acacia_loader::HandleState;
#[cfg(feature = "editor-package-acacia-rendering2d")]
use std::collections::HashSet;

use super::ViewportImportStore;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct ViewportAssetStatus {
    pub sprites: usize,
    pub anim_clips: usize,
    pub tilesets: usize,
    pub tile_data: usize,
    pub loading: usize,
    pub failed: usize,
    pub missing: usize,
}

pub(super) fn read_imported_output(
    store: &ViewportImportStore,
    id: AssetId,
) -> Result<Option<Vec<u8>>, acacia_asset::AssetRegistryError> {
    store.store.read_output(&store.target, id)
}

pub(super) fn preload_viewport_asset_handles(world: &World) {
    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    let _ = world;
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    {
        let refs = collect_viewport_asset_refs(world);
        let Some(server) = world.get_resource::<AssetServer>() else {
            return;
        };
        for id in refs.sprites {
            server.load::<acacia_render2d::Sprite>(id);
        }
        #[cfg(feature = "editor-package-acacia-animation2d")]
        {
            for id in refs.anim_clips {
                server.load::<acacia_animation2d::AnimationClip2D>(id);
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

pub(super) fn viewport_asset_status(world: &World) -> ViewportAssetStatus {
    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    {
        let _ = world;
        ViewportAssetStatus::default()
    }
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    {
        let refs = collect_viewport_asset_refs(world);
        let mut status = ViewportAssetStatus {
            sprites: refs.sprites.len(),
            anim_clips: refs.anim_clips.len(),
            tilesets: refs.tilesets.len(),
            tile_data: refs.tile_data.len(),
            ..Default::default()
        };
        let Some(server) = world.get_resource::<AssetServer>() else {
            status.missing =
                status.sprites + status.anim_clips + status.tilesets + status.tile_data;
            return status;
        };

        count_asset_states::<acacia_render2d::Sprite>(&server, &refs.sprites, &mut status);
        #[cfg(feature = "editor-package-acacia-animation2d")]
        {
            count_asset_states::<acacia_animation2d::AnimationClip2D>(
                &server,
                &refs.anim_clips,
                &mut status,
            );
        }
        #[cfg(feature = "editor-package-acacia-tilemap")]
        {
            count_asset_states::<acacia_tilemap::Tileset>(&server, &refs.tilesets, &mut status);
            count_asset_states::<acacia_tilemap::TileData>(&server, &refs.tile_data, &mut status);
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
}

#[cfg(feature = "editor-package-acacia-rendering2d")]
fn collect_viewport_asset_refs(world: &World) -> ViewportAssetRefs {
    let mut refs = ViewportAssetRefs::default();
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

#[cfg(feature = "editor-package-acacia-rendering2d")]
fn push_asset_id(ids: &mut HashSet<AssetId>, id: AssetId) {
    if id != AssetId::NIL {
        ids.insert(id);
    }
}

#[cfg(feature = "editor-package-acacia-rendering2d")]
fn count_asset_states<T: acacia_core::Asset>(
    server: &AssetServer,
    ids: &HashSet<AssetId>,
    status: &mut ViewportAssetStatus,
) {
    for id in ids {
        match server
            .get_handle::<T>(*id)
            .map(|handle| handle.state())
            .unwrap_or(HandleState::Missing)
        {
            HandleState::Loading => status.loading += 1,
            HandleState::Failed => status.failed += 1,
            HandleState::Missing | HandleState::NotLoaded => status.missing += 1,
            HandleState::Loaded => {}
        }
    }
}
