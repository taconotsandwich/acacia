use acacia_core::AssetId;
use acacia_ecs::{IncludeInactive, World};
use acacia_loader::AssetServer;
#[cfg(any(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-tilemap3d",
    feature = "editor-package-acacia-ui"
))]
use acacia_loader::HandleState;
#[cfg(any(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-tilemap3d",
    feature = "editor-package-acacia-ui"
))]
use std::collections::HashSet;

use super::ViewportImportStore;

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct ViewportAssetStatus {
    pub sprites: usize,
    pub anim_clips: usize,
    pub tilesets: usize,
    pub tile_data: usize,
    pub shape_profiles: usize,
    pub ui_documents: usize,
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
    #[cfg(feature = "editor-package-acacia-ui")]
    if let Some(server) = world.get_resource::<AssetServer>() {
        for id in collect_ui_document_refs(world) {
            server.load::<acacia_ui::CompiledUiDocument>(id);
        }
    }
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

pub(super) fn viewport_asset_status(world: &World) -> ViewportAssetStatus {
    let status = viewport_2d_asset_status(world);
    #[cfg(feature = "editor-package-acacia-tilemap3d")]
    let status = with_tilemap3d_asset_status(world, status);
    #[cfg(not(feature = "editor-package-acacia-ui"))]
    return status;
    #[cfg(feature = "editor-package-acacia-ui")]
    {
        let mut status = status;
        let documents = collect_ui_document_refs(world);
        status.ui_documents = documents.len();
        match world.get_resource::<AssetServer>() {
            Some(server) => {
                count_asset_states::<acacia_ui::CompiledUiDocument>(
                    &server,
                    &documents,
                    &mut status,
                );
            }
            _ => {
                status.missing += documents.len();
            }
        }
        status
    }
}

/// Count the tilesets and cell data the world's `Tilemap3D`s reference,
/// with the 2D ones: a capture waits for them like for any tile asset.
#[cfg(feature = "editor-package-acacia-tilemap3d")]
fn with_tilemap3d_asset_status(
    world: &World,
    mut status: ViewportAssetStatus,
) -> ViewportAssetStatus {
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
    count_asset_states::<Tileset3D>(&server, &tilesets, &mut status);
    count_asset_states::<TileData3D>(&server, &tile_data, &mut status);
    status
}

#[cfg(feature = "editor-package-acacia-ui")]
fn collect_ui_document_refs(world: &World) -> HashSet<AssetId> {
    let mut documents = HashSet::new();
    world.for_each_instance::<acacia_ui::UICanvas>(IncludeInactive, |_, canvas| {
        push_asset_id(&mut documents, canvas.document.id());
    });
    documents
}

fn viewport_2d_asset_status(world: &World) -> ViewportAssetStatus {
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
        count_asset_states::<acacia_terrain::terrain2d::ShapeProfile>(
            &server,
            &refs.shape_profiles,
            &mut status,
        );
        count_asset_states::<acacia_render2d::Sprite>(&server, &refs.sprites, &mut status);
        #[cfg(feature = "editor-package-acacia-animation2d")]
        {
            count_asset_states::<acacia_animation2d::SpriteAnimationClip>(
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
    feature = "editor-package-acacia-tilemap3d",
    feature = "editor-package-acacia-ui"
))]
fn push_asset_id(ids: &mut HashSet<AssetId>, id: AssetId) {
    if id != AssetId::NIL {
        ids.insert(id);
    }
}

#[cfg(any(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-tilemap3d",
    feature = "editor-package-acacia-ui"
))]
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
