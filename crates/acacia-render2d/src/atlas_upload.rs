//! Sprite-atlas GPU upload bridge.
//!
//! `TextureAtlas.gpu_texture` is logically the bridge between a loaded
//! [`acacia_image::Texture`] (the CPU-side pixel buffer the asset server hydrates
//! into the atlas) and a wgpu [`GpuTextureId`]. But the atlas asset is shared
//! across the world through an `Arc<TextureAtlas>` (via [`acacia_loader::Handle`]),
//! so we can't mutate the field after load.
//!
//! Instead we keep a side-table resource [`SpriteAtlasTextures`] mapped from
//! `AssetId(TextureAtlas) → GpuTextureId`. Each frame an exclusive
//! `Phase::PreRender` system walks every entity with a `SpriteRenderer`,
//! resolves the atlas's [`Handle<Texture>`], and uploads pending images to the
//! [`TextureStore`] as `Rgba8UnormSrgb`. The collect step in
//! `render_feature::collect_sprites` reads through the resource as a fallback
//! when the atlas's own `gpu_texture` field is `None`, preserving the existing
//! test fixtures that hand-populate the atlas.
//!
//! The same pass also uploads sprite-authored normal maps into
//! `SpriteNormalMapBindings` using linear GPU formats so the lit sprite shader
//! samples normals without sRGB gamma conversion.

use acacia_app::{App, Plugin};
use acacia_core::{AssetId, Resource, TextureColorSpace, TypedComponentTypeId};
use acacia_ecs::Phase;
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_image::Texture;
use acacia_loader::Handle;
use std::collections::HashMap;

use crate::effective_sprite::{EffectiveSpriteContributor, resolve_effective_sprite, select_for_table, snapshot_into};
use crate::frame_prep::SpriteNormalMapBindings;
use crate::renderer::SpriteRenderer;
use crate::sprite_asset::Sprite;
use crate::sprite_mask::SpriteMask;

/// Side-table cache mapping `AssetId(TextureAtlas)` to the GPU texture handle
/// produced by the upload bridge. Populated by
/// [`upload_sprite_atlas_textures_system`] in `Phase::PreRender`.
#[derive(Debug, Default)]
pub struct SpriteAtlasTextures {
    entries: HashMap<AssetId, GpuTextureId>,
}

impl Resource for SpriteAtlasTextures {}

#[derive(Debug, Default)]
pub(crate) struct SpriteAtlasUploadScratch {
    pending_atlases: Vec<(AssetId, std::sync::Arc<Texture>)>,
    pending_normals: Vec<(AssetId, std::sync::Arc<Texture>)>,
    sprite_overrides: Vec<EffectiveSpriteContributor>,
    active_overrides: Vec<EffectiveSpriteContributor>,
}

impl Resource for SpriteAtlasUploadScratch {}

impl SpriteAtlasTextures {
    pub fn new() -> Self {
        Self::default()
    }

    /// Look up an uploaded atlas texture by asset id. Returns `None` if the
    /// atlas hasn't been uploaded yet (e.g. its `Texture` hasn't finished
    /// loading) or never went through this bridge.
    pub fn get(&self, atlas_id: AssetId) -> Option<GpuTextureId> {
        self.entries.get(&atlas_id).copied()
    }

    /// Insert an uploaded texture handle for `atlas_id`. Used by upload
    /// systems outside this crate (e.g. `acacia_tilemap`'s tileset-atlas
    /// upload) that share the same side-table cache.
    pub fn insert(&mut self, atlas_id: AssetId, handle: GpuTextureId) {
        self.entries.insert(atlas_id, handle);
    }

    /// True iff `atlas_id` already has an uploaded texture in this cache.
    /// Convenience for upload systems that need to skip already-cached entries.
    pub fn contains(&self, atlas_id: AssetId) -> bool {
        self.entries.contains_key(&atlas_id)
    }

    /// Number of atlases currently cached. Useful for tests / metrics.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Upload an [`Texture`] to the GPU as a 2D texture. Returns the
/// [`GpuTextureId`] on success or `None` when the image data isn't yet
/// ready (mip-level missing, format unsupported by adapter, write_mip
/// failure). Exposed for cross-crate atlas uploads (e.g.
/// `acacia_tilemap`'s tileset-atlas upload) that share the same
/// [`SpriteAtlasTextures`] cache.
pub fn upload_image(gpu: &GpuDevice, textures: &mut TextureStore, image: &Texture) -> Option<GpuTextureId> {
    acacia_render::texture_upload::upload_image_texture(gpu, textures, image, TextureColorSpace::Srgb, "sprite_atlas")
}

pub fn upload_normal_image(gpu: &GpuDevice, textures: &mut TextureStore, image: &Texture) -> Option<GpuTextureId> {
    acacia_render::texture_upload::upload_image_texture(
        gpu,
        textures,
        image,
        TextureColorSpace::Linear,
        "sprite_normal",
    )
}

fn canonical_handle<T: acacia_core::Asset + 'static>(
    server: Option<&acacia_loader::AssetServer>,
    handle: &Handle<T>,
) -> Handle<T> {
    match server {
        Some(server) => server
            .get_handle::<T>(handle.id())
            .unwrap_or_else(|| server.load::<T>(handle.id())),
        None => handle.clone(),
    }
}

/// `Phase::PreRender` system: walk every entity with a `SpriteRenderer`,
/// resolve each sprite's atlas, and upload its image to the GPU if not
/// already cached. Idempotent — once an atlas has a `GpuTextureId` in the
/// cache, subsequent frames skip the upload.
///
/// Runs as an exclusive system because it needs `&mut GpuDevice` (well,
/// `&GpuDevice` from a resource lock) and `&mut TextureStore` in addition
/// to walking the world.
pub fn upload_sprite_atlas_textures_system(world: &mut acacia_ecs::world::World) {
    // Bail out if GPU isn't initialised (headless tests).
    if world.get_resource::<GpuDevice>().is_none() || world.get_resource::<TextureStore>().is_none() {
        return;
    }

    // Sprite assets reference their dependencies through `Handle<T>` fields
    // populated by the loader using `Handle::<T>::new(id)` — these are
    // *independent* HandleInner objects, not the server's tracked handles.
    // To observe load completion we have to resolve each dependency through
    // the server's canonical handle table (mirrors `canonical_image_handle`
    // in `acacia-material`).
    let renderer_tid = TypedComponentTypeId::<SpriteRenderer>::of();
    let mask_tid = TypedComponentTypeId::<SpriteMask>::of();
    let mut scratch = world.remove_resource::<SpriteAtlasUploadScratch>().unwrap_or_default();
    scratch.pending_atlases.clear();
    scratch.pending_normals.clear();
    snapshot_into(world, &mut scratch.sprite_overrides);
    let atlas_cache_present = world.get_resource::<SpriteAtlasTextures>().is_some();
    let normal_cache_present = world.get_resource::<SpriteNormalMapBindings>().is_some();
    for table in world.archetypes().tables() {
        let has_renderer = table.has_component(renderer_tid.value());
        let has_mask = table.has_component(mask_tid.value());
        if !has_renderer && !has_mask {
            continue;
        }
        if has_renderer {
            select_for_table(&scratch.sprite_overrides, table, &mut scratch.active_overrides);
        }
        for (_, entity) in table.rows() {
            if has_renderer && let Some(renderer) = world.get_component_with_id(entity, renderer_tid) {
                let authored_sprite = resolve_effective_sprite(&scratch.active_overrides, world, entity)
                    .unwrap_or_else(|| renderer.sprite.clone());
                queue_sprite_atlas_upload(
                    world,
                    &authored_sprite,
                    atlas_cache_present,
                    normal_cache_present,
                    true,
                    &mut scratch.pending_atlases,
                    &mut scratch.pending_normals,
                );
            }
            if has_mask && let Some(mask) = world.get_component_with_id(entity, mask_tid) {
                queue_sprite_atlas_upload(
                    world,
                    &mask.sprite,
                    atlas_cache_present,
                    normal_cache_present,
                    false,
                    &mut scratch.pending_atlases,
                    &mut scratch.pending_normals,
                );
            }
        }
    }

    if scratch.pending_atlases.is_empty() && scratch.pending_normals.is_empty() {
        world.insert_resource(scratch);
        return;
    }
    tracing::info!(
        "sprite atlas upload: uploading {} atlas(es), {} normal map(s)",
        scratch.pending_atlases.len(),
        scratch.pending_normals.len()
    );

    // Ensure the cache resource exists before we start writing into it.
    if world.get_resource::<SpriteAtlasTextures>().is_none() {
        world.insert_resource(SpriteAtlasTextures::new());
    }
    if world.get_resource::<SpriteNormalMapBindings>().is_none() {
        world.insert_resource(SpriteNormalMapBindings::new());
    }

    // Pull the gpu+texture-store resources out so we can call into them
    // mutably without holding world refs across the walk.
    let gpu = world.remove_resource::<GpuDevice>().expect("gpu present");
    let mut textures = world.remove_resource::<TextureStore>().expect("texture store present");
    let mut cache = world
        .remove_resource::<SpriteAtlasTextures>()
        .expect("cache inserted above");
    let mut normal_cache = world
        .remove_resource::<SpriteNormalMapBindings>()
        .expect("normal cache inserted above");

    for (atlas_id, image) in scratch.pending_atlases.drain(..) {
        if let Some(handle) = upload_image(&gpu, &mut textures, &image) {
            cache.entries.insert(atlas_id, handle);
        }
    }
    for (image_id, image) in scratch.pending_normals.drain(..) {
        if let Some(handle) = upload_normal_image(&gpu, &mut textures, &image) {
            normal_cache.insert(image_id, handle);
        }
    }

    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(cache);
    world.insert_resource(normal_cache);
    world.insert_resource(scratch);
}

fn queue_sprite_atlas_upload(
    world: &acacia_ecs::world::World,
    authored_sprite: &Handle<Sprite>,
    atlas_cache_present: bool,
    normal_cache_present: bool,
    include_normals: bool,
    pending_atlases: &mut Vec<(AssetId, std::sync::Arc<Texture>)>,
    pending_normals: &mut Vec<(AssetId, std::sync::Arc<Texture>)>,
) {
    let server = world.get_resource::<acacia_loader::AssetServer>();
    let sprite_handle = canonical_handle(server.as_deref(), authored_sprite);
    let Some(sprite) = sprite_handle.get() else {
        return;
    };
    let atlas_id = sprite.atlas.id();
    if atlas_id == AssetId::NIL {
        return;
    }
    if atlas_cache_present
        && let Some(cache) = world.get_resource::<SpriteAtlasTextures>()
        && cache.entries.contains_key(&atlas_id)
    {
        if include_normals {
            upload_sprite_normal_map(server.as_deref(), &sprite, normal_cache_present, world, pending_normals);
        }
        return;
    }
    let atlas_already_pending = pending_atlases.iter().any(|(id, _)| *id == atlas_id);
    let atlas_handle = canonical_handle(server.as_deref(), &sprite.atlas);
    let Some(atlas) = atlas_handle.get() else {
        if include_normals {
            upload_sprite_normal_map(server.as_deref(), &sprite, normal_cache_present, world, pending_normals);
        }
        return;
    };
    if !atlas_already_pending
        && atlas.gpu_texture.is_none()
        && let Some(texture_handle) = atlas.texture.as_ref()
    {
        let image_id = texture_handle.id();
        if image_id != AssetId::NIL {
            let image_handle = canonical_handle(server.as_deref(), texture_handle);
            if let Some(image) = image_handle.get() {
                pending_atlases.push((atlas_id, image));
            }
        }
    }
    if include_normals {
        upload_sprite_normal_map(server.as_deref(), &sprite, normal_cache_present, world, pending_normals);
    }
}

fn upload_sprite_normal_map(
    server: Option<&acacia_loader::AssetServer>,
    sprite: &Sprite,
    normal_cache_present: bool,
    world: &acacia_ecs::world::World,
    pending_normals: &mut Vec<(AssetId, std::sync::Arc<Texture>)>,
) {
    let Some(normal_handle) = sprite.normal_map.as_ref() else {
        return;
    };
    let image_id = normal_handle.id();
    if image_id == AssetId::NIL {
        return;
    }
    if normal_cache_present
        && let Some(cache) = world.get_resource::<SpriteNormalMapBindings>()
        && cache.get(image_id).is_some()
    {
        return;
    }
    if pending_normals.iter().any(|(id, _)| *id == image_id) {
        return;
    }
    let image_handle = canonical_handle(server, normal_handle);
    if let Some(image) = image_handle.get() {
        pending_normals.push((image_id, image));
    }
}

/// Plugin registration helper used by `RenderPlugin2D`.
pub(crate) fn register_atlas_upload_system(app: &mut App) {
    if app.world.get_resource::<SpriteAtlasTextures>().is_none() {
        app.add_resource(SpriteAtlasTextures::new());
    }
    if app.world.get_resource::<SpriteNormalMapBindings>().is_none() {
        app.add_resource(SpriteNormalMapBindings::new());
    }
    if app.world.get_resource::<SpriteAtlasUploadScratch>().is_none() {
        app.add_resource(SpriteAtlasUploadScratch::default());
    }
    app.add_exclusive_system(Phase::PreRender, upload_sprite_atlas_textures_system);
}

/// Stand-alone plugin variant for projects that bundle `SpritePlugin` without
/// the GPU render plugin (rare; main use is unit tests that want the cache
/// resource initialised).
pub struct SpriteAtlasUploadPlugin;

impl Plugin for SpriteAtlasUploadPlugin {
    fn build(&self, app: &mut App) {
        register_atlas_upload_system(app);
    }
}

#[cfg(test)]
#[path = "tests/atlas_upload/mod.rs"]
mod tests;
