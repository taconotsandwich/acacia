//! Tileset-atlas GPU upload bridge.
//!
//! Mirrors `acacia_render2d::atlas_upload::upload_sprite_atlas_textures_system`
//! but walks `Tilemap2D` entities. Tileset atlases reference the same
//! `TextureAtlas` type as sprite atlases and share the
//! [`SpriteAtlasTextures`](acacia_render2d::SpriteAtlasTextures) side-table
//! cache resource, so the tilemap render path can look up uploaded
//! textures by atlas asset id without duplicating the cache.
//!
//! The sprite upload system only walks `SpriteRenderer` components, so
//! atlases referenced exclusively by `Tilemap2D` entities (the typical
//! shape for tile-grid scenes) need this complementary system to ever
//! reach the GPU.

use acacia_app::{App, Plugin};
use acacia_core::{AssetId, ComponentTypeId};
use acacia_ecs::{IncludeInactive, Phase};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_image::Texture;
use acacia_loader::AssetServer;
use acacia_render2d::{atlas_upload::upload_image, SpriteAtlasTextures, TextureAtlas};

use crate::tilemap::Tilemap2D;
use crate::tileset::canonical_tileset_handle;

/// `PreRender` system: walks every entity with a `Tilemap2D`, resolves the
/// referenced `Tileset.atlas` through the server's canonical handle table
/// (mirrors the sprite upload pattern), and uploads any not-yet-cached
/// atlases into the shared [`SpriteAtlasTextures`] cache. Idempotent once
/// the atlas image has been uploaded.
pub fn upload_tilemap_atlas_textures_system(world: &mut acacia_ecs::world::World) {
    if world.get_resource::<GpuDevice>().is_none() || world.get_resource::<TextureStore>().is_none()
    {
        return;
    }

    let tilemap_tid = ComponentTypeId::of::<Tilemap2D>();
    let mut pending: Vec<(AssetId, std::sync::Arc<Texture>)> = Vec::new();
    let cache_present = world.get_resource::<SpriteAtlasTextures>().is_some();

    for table in world.archetypes().tables(IncludeInactive) {
        if !table.has_component(tilemap_tid) {
            continue;
        }
        for (_, entity) in table.rows(IncludeInactive) {
            let Some(tilemap) = world.get_component::<Tilemap2D>(entity) else {
                continue;
            };
            let server = world.get_resource::<AssetServer>();
            let tileset_handle = canonical_tileset_handle(server.as_deref(), tilemap.tileset());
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

            let atlas_handle = match server.as_deref() {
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
            let image_handle = match server.as_deref() {
                Some(server) => server
                    .get_handle::<Texture>(image_id)
                    .unwrap_or_else(|| server.load::<Texture>(image_id)),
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
