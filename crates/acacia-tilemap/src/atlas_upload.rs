//! Tileset-atlas GPU upload bridge.
//!
//! Mirrors `acacia_render2d::atlas_upload::upload_sprite_atlas_textures_system`
//! but walks `Tilemap` entities. Tileset atlases reference the same
//! `TextureAtlas` type as sprite atlases and share the
//! [`SpriteAtlasTextures`](acacia_render2d::SpriteAtlasTextures) side-table
//! cache resource, so the tilemap render path can look up uploaded
//! textures by atlas asset id without duplicating the cache.
//!
//! The sprite upload system only walks `SpriteRenderer` components, so
//! atlases referenced exclusively by `Tilemap` entities (the typical
//! shape for tile-grid scenes) need this complementary system to ever
//! reach the GPU.

use acacia_app::{App, Plugin};
use acacia_core::{AssetId, ComponentTypeId};
use acacia_ecs::Phase;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_image::Image;
use acacia_loader::{AssetServer, Handle};
use acacia_render2d::{atlas_upload::upload_image, SpriteAtlasTextures, TextureAtlas};

use crate::tilemap::Tilemap;
use crate::tileset::Tileset;

/// `PreRender` system: walks every entity with a `Tilemap`, resolves the
/// referenced `Tileset.atlas` through the server's canonical handle table
/// (mirrors the sprite upload pattern), and uploads any not-yet-cached
/// atlases into the shared [`SpriteAtlasTextures`] cache. Idempotent once
/// the atlas image has been uploaded.
pub fn upload_tilemap_atlas_textures_system(world: &mut acacia_ecs::world::World) {
    if world.get_resource::<GpuDevice>().is_none() || world.get_resource::<TextureStore>().is_none()
    {
        return;
    }

    let tilemap_tid = ComponentTypeId::of::<Tilemap>();
    let mut pending: Vec<(AssetId, std::sync::Arc<Image>)> = Vec::new();
    let cache_present = world.get_resource::<SpriteAtlasTextures>().is_some();

    for table in world.archetypes().tables_iter() {
        if !table.has_component(tilemap_tid) {
            continue;
        }
        for &entity in table.entities() {
            let Some(tilemap) = world.get_component::<Tilemap>(entity) else {
                continue;
            };
            let server = world.get_resource::<AssetServer>();
            let tileset_handle = canonical_tileset_handle(server, tilemap.tileset());
            let Some(tileset) = tileset_handle.get() else {
                continue;
            };
            let atlas_id = tileset.atlas.id();
            if atlas_id == AssetId::NIL {
                continue;
            }
            if cache_present {
                if let Some(cache) = world.get_resource::<SpriteAtlasTextures>() {
                    if cache.contains(atlas_id) {
                        continue;
                    }
                }
            }
            if pending.iter().any(|(id, _)| *id == atlas_id) {
                continue;
            }

            let atlas_handle = match server {
                Some(server) => server
                    .get_handle::<TextureAtlas>(atlas_id)
                    .unwrap_or_else(|| server.load::<TextureAtlas>(atlas_id)),
                None => tileset.atlas.clone(),
            };
            let Some(atlas) = atlas_handle.get() else {
                continue;
            };
            if atlas.gpu_texture.is_some() {
                // Hand-populated fixture path — nothing to upload.
                continue;
            }
            let Some(texture_handle) = atlas.texture.as_ref() else {
                continue;
            };
            let image_id = texture_handle.id();
            if image_id == AssetId::NIL {
                continue;
            }
            let image_handle = match server {
                Some(server) => server
                    .get_handle::<Image>(image_id)
                    .unwrap_or_else(|| server.load::<Image>(image_id)),
                None => texture_handle.clone(),
            };
            let Some(image) = image_handle.get() else {
                continue;
            };
            pending.push((atlas_id, image));
        }
    }

    if pending.is_empty() {
        return;
    }
    tracing::info!(
        "tilemap atlas upload: uploading {} atlas(es)",
        pending.len()
    );

    if world.get_resource::<SpriteAtlasTextures>().is_none() {
        world.insert_resource(SpriteAtlasTextures::new());
    }

    let gpu = world.remove_resource::<GpuDevice>().expect("gpu present");
    let mut textures = world
        .remove_resource::<TextureStore>()
        .expect("texture store present");
    let mut cache = world
        .remove_resource::<SpriteAtlasTextures>()
        .expect("cache inserted above");

    for (atlas_id, image) in pending {
        if let Some(handle) = upload_image(&gpu, &mut textures, &image) {
            cache.insert(atlas_id, handle);
        }
    }

    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(cache);
}

fn canonical_tileset_handle(
    server: Option<&AssetServer>,
    handle: &Handle<Tileset>,
) -> Handle<Tileset> {
    match server {
        Some(server) => server
            .get_handle::<Tileset>(handle.id())
            .unwrap_or_else(|| server.load::<Tileset>(handle.id())),
        None => handle.clone(),
    }
}

/// Plugin registration helper used by [`crate::TilemapRenderPlugin`].
pub(crate) fn register_tilemap_atlas_upload_system(app: &mut App) {
    if app.world.get_resource::<SpriteAtlasTextures>().is_none() {
        app.add_resource(SpriteAtlasTextures::new());
    }
    app.add_exclusive_system(Phase::PreRender, upload_tilemap_atlas_textures_system);
}

/// Stand-alone plugin variant for projects that bundle `TilemapPlugin`
/// without the GPU render plugin (rare; main use is tests that want the
/// cache resource initialised).
pub struct TilemapAtlasUploadPlugin;

impl Plugin for TilemapAtlasUploadPlugin {
    fn build(&self, app: &mut App) {
        register_tilemap_atlas_upload_system(app);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_loader::loader::{AssetLoader, LoadContext};
    use glam::UVec2;

    struct TestTilesetLoader;

    impl AssetLoader for TestTilesetLoader {
        type Asset = Tileset;

        fn load(
            &self,
            _bytes: &[u8],
            _ctx: &mut LoadContext,
        ) -> Result<Tileset, acacia_loader::AssetError> {
            Ok(Tileset {
                atlas: Handle::<TextureAtlas>::new(AssetId::new()),
                tile_size: UVec2::new(16, 16),
                tiles: Vec::new(),
            })
        }

        fn extensions(&self) -> &[&str] {
            &["test-tileset"]
        }
    }

    #[test]
    fn canonical_tileset_handle_resolves_bare_handle_from_asset_server() {
        let id = AssetId::new();
        let mut server = AssetServer::new();
        server.register_loader(TestTilesetLoader);
        let loaded = server.load_from_bytes::<Tileset>(id, b"tileset");
        assert!(loaded.get().is_some());

        let bare = Handle::<Tileset>::new(id);
        assert!(bare.get().is_none());

        let resolved = canonical_tileset_handle(Some(&server), &bare);
        assert_eq!(resolved.id(), id);
        assert!(resolved.get().is_some());
    }
}
