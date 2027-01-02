//! Tileset2D-atlas and companion normal-map GPU upload bridge.
//!
//! Mirrors `acacia_render2d::atlas_upload::upload_sprite_atlas_textures_system`
//! but walks `Tilemap2D` entities. Tileset2D atlases reference the same
//! `TextureAtlas` type as sprite atlases and share the
//! [`SpriteAtlasTextures`](acacia_render2d::SpriteAtlasTextures) side-table
//! cache resource, while optional companion normal maps upload as linear
//! textures into [`SpriteNormalMapBindings`](acacia_render2d::SpriteNormalMapBindings).

use crate::engine::tilemap2d::Tilemap2DHandles;
use std::sync::Arc;

use acacia_app::{App, Plugin};
use acacia_core::{AssetId, ComponentTypeId};
use acacia_ecs::Phase;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_image::Texture;
use acacia_loader::AssetServer;
use acacia_render2d::atlas_upload::{upload_image, upload_normal_image};
use acacia_render2d::{SpriteAtlasTextures, SpriteNormalMapBindings, TextureAtlas};

use crate::tilemap::Tilemap2D;
use crate::tileset::Tileset2D;

/// `PreRender` system: walks every entity with a `Tilemap2D`, resolves the
/// referenced `Tileset2D.atlas` and optional `Tileset2D.normal_atlas` through
/// the server's canonical handle table, and uploads any not-yet-cached
/// textures into [`SpriteAtlasTextures`] (sRGB) and
/// [`SpriteNormalMapBindings`] (linear). Idempotent once uploaded.
pub fn upload_tilemap_atlas_textures_system(world: &mut acacia_ecs::world::World) {
    if world.get_resource::<GpuDevice>().is_none() || world.get_resource::<TextureStore>().is_none() {
        return;
    }

    let tilemap_tid = ComponentTypeId::of::<Tilemap2D>();
    let mut pending_atlases: Vec<(AssetId, Arc<Texture>)> = Vec::new();
    let mut pending_normals: Vec<(AssetId, Arc<Texture>)> = Vec::new();
    let atlas_cache_present = world.get_resource::<SpriteAtlasTextures>().is_some();
    let normal_cache_present = world.get_resource::<SpriteNormalMapBindings>().is_some();

    for table in world.archetypes().tables() {
        if !table.has_component(tilemap_tid) {
            continue;
        }
        for (_, entity) in table.rows() {
            let Some(tilemap) = world.get_component::<Tilemap2D>(entity) else {
                continue;
            };
            let server = world.get_resource::<AssetServer>();
            let tileset_handle = AssetServer::canonical_handle(server.as_deref(), tilemap.tileset_handle());
            let Some(tileset) = tileset_handle.get() else {
                continue;
            };
            queue_tileset_atlas(
                world,
                server.as_deref(),
                &tileset,
                atlas_cache_present,
                &mut pending_atlases,
            );
            queue_tileset_normal_atlas(
                world,
                server.as_deref(),
                &tileset,
                normal_cache_present,
                &mut pending_normals,
            );
        }
    }

    if pending_atlases.is_empty() && pending_normals.is_empty() {
        return;
    }
    tracing::info!(
        "tilemap atlas upload: uploading {} atlas(es), {} normal map(s)",
        pending_atlases.len(),
        pending_normals.len()
    );

    if world.get_resource::<SpriteAtlasTextures>().is_none() {
        world.insert_resource(SpriteAtlasTextures::new());
    }
    if world.get_resource::<SpriteNormalMapBindings>().is_none() {
        world.insert_resource(SpriteNormalMapBindings::new());
    }

    let gpu = world.remove_resource::<GpuDevice>().expect("gpu present");
    let mut textures = world.remove_resource::<TextureStore>().expect("texture store present");
    let mut cache = world
        .remove_resource::<SpriteAtlasTextures>()
        .expect("cache inserted above");
    let mut normal_cache = world
        .remove_resource::<SpriteNormalMapBindings>()
        .expect("normal cache inserted above");

    for (atlas_id, image) in pending_atlases {
        if let Some(handle) = upload_image(&gpu, &mut textures, &image) {
            cache.insert(atlas_id, handle);
        }
    }
    for (normal_id, image) in pending_normals {
        if let Some(handle) = upload_normal_image(&gpu, &mut textures, &image) {
            normal_cache.insert(normal_id, handle);
        }
    }

    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(cache);
    world.insert_resource(normal_cache);
}

fn queue_tileset_atlas(
    world: &acacia_ecs::world::World,
    server: Option<&AssetServer>,
    tileset: &Tileset2D,
    cache_present: bool,
    pending: &mut Vec<(AssetId, Arc<Texture>)>,
) {
    let atlas_id = tileset.atlas.id();
    if atlas_id == AssetId::NIL {
        return;
    }
    if cache_present
        && let Some(cache) = world.get_resource::<SpriteAtlasTextures>()
        && cache.contains(atlas_id)
    {
        return;
    }
    if pending.iter().any(|(id, _)| *id == atlas_id) {
        return;
    }

    let atlas_handle = if tileset.atlas.get().is_some() {
        tileset.atlas.clone()
    } else {
        match server {
            Some(server) => server
                .get_handle::<TextureAtlas>(atlas_id)
                .unwrap_or_else(|| server.load::<TextureAtlas>(atlas_id)),
            None => tileset.atlas.clone(),
        }
    };
    let Some(atlas) = atlas_handle.get() else {
        return;
    };
    if acacia_render2d::engine::atlas_gpu_texture(&atlas).is_some() {
        return;
    }
    let Some(texture_handle) = acacia_render2d::engine::atlas_texture(&atlas) else {
        return;
    };
    let image_id = texture_handle.id();
    if image_id == AssetId::NIL {
        return;
    }
    let image_handle = if texture_handle.get().is_some() {
        texture_handle.clone()
    } else {
        match server {
            Some(server) => server
                .get_handle::<Texture>(image_id)
                .unwrap_or_else(|| server.load::<Texture>(image_id)),
            None => texture_handle.clone(),
        }
    };
    if let Some(image) = image_handle.get() {
        pending.push((atlas_id, image));
    }
}

fn queue_tileset_normal_atlas(
    world: &acacia_ecs::world::World,
    server: Option<&AssetServer>,
    tileset: &Tileset2D,
    cache_present: bool,
    pending: &mut Vec<(AssetId, Arc<Texture>)>,
) {
    let Some(normal_handle) = tileset.normal_atlas.as_ref() else {
        return;
    };
    let normal_id = normal_handle.id();
    if normal_id == AssetId::NIL {
        return;
    }
    if cache_present
        && let Some(cache) = world.get_resource::<SpriteNormalMapBindings>()
        && cache.get(normal_id).is_some()
    {
        return;
    }
    if pending.iter().any(|(id, _)| *id == normal_id) {
        return;
    }
    let image_handle = if normal_handle.get().is_some() {
        normal_handle.clone()
    } else {
        match server {
            Some(server) => server
                .get_handle::<Texture>(normal_id)
                .unwrap_or_else(|| server.load::<Texture>(normal_id)),
            None => normal_handle.clone(),
        }
    };
    if let Some(image) = image_handle.get() {
        pending.push((normal_id, image));
    }
}

/// Plugin registration helper used by [`crate::TilemapRenderPlugin2D`].
pub(crate) fn register_tilemap_atlas_upload_system(app: &mut App) {
    if app.world.get_resource::<SpriteAtlasTextures>().is_none() {
        app.add_resource(SpriteAtlasTextures::new());
    }
    if app.world.get_resource::<SpriteNormalMapBindings>().is_none() {
        app.add_resource(SpriteNormalMapBindings::new());
    }
    app.add_exclusive_system(Phase::PreRender, upload_tilemap_atlas_textures_system);
}

/// Stand-alone plugin variant for projects that bundle `TilemapPlugin2D`
/// without the GPU render plugin (rare; main use is tests that want the
/// cache resource initialised).
pub struct TilemapAtlasUploadPlugin;

impl Plugin for TilemapAtlasUploadPlugin {
    fn build(&self, app: &mut App) {
        register_tilemap_atlas_upload_system(app);
    }
}

#[cfg(test)]
#[path = "tests/atlas_upload/mod.rs"]
mod tests;
