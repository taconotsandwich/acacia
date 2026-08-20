//! Sprite-atlas GPU upload bridge.
//!
//! `TextureAtlas.gpu_texture` is logically the bridge between a loaded
//! [`acacia_image::Texture`] (the CPU-side pixel buffer the asset server hydrates
//! into the atlas) and a wgpu [`TextureHandle`]. But the atlas asset is shared
//! across the world through an `Arc<TextureAtlas>` (via [`acacia_loader::Handle`]),
//! so we can't mutate the field after load.
//!
//! Instead we keep a side-table resource [`SpriteAtlasTextures`] mapped from
//! `AssetId(TextureAtlas) → TextureHandle`. Each frame an exclusive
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
use acacia_core::{AssetId, Resource, TypedComponentTypeId};
use acacia_ecs::Phase;
use acacia_gpu::{GpuDevice, TextureHandle, TextureStore};
use acacia_image::{ImageFormat, Texture};
use acacia_loader::Handle;
use std::collections::HashMap;

use crate::effective_sprite::{
    resolve_effective_sprite, select_for_table, snapshot_into, EffectiveSpriteContributor,
};
use crate::frame_prep::SpriteNormalMapBindings;
use crate::renderer::SpriteRenderer;
use crate::sprite_asset::Sprite;

/// Side-table cache mapping `AssetId(TextureAtlas)` to the GPU texture handle
/// produced by the upload bridge. Populated by
/// [`upload_sprite_atlas_textures_system`] in `Phase::PreRender`.
#[derive(Debug, Default)]
pub struct SpriteAtlasTextures {
    entries: HashMap<AssetId, TextureHandle>,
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
    pub fn get(&self, atlas_id: AssetId) -> Option<TextureHandle> {
        self.entries.get(&atlas_id).copied()
    }

    /// Insert an uploaded texture handle for `atlas_id`. Used by upload
    /// systems outside this crate (e.g. `acacia_tilemap`'s tileset-atlas
    /// upload) that share the same side-table cache.
    pub fn insert(&mut self, atlas_id: AssetId, handle: TextureHandle) {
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

/// Round mip dimensions up to the nearest block boundary for the given format.
///
/// `Queue::write_texture` rejects copies whose width/height aren't multiples
/// of the destination format's block dimensions. Block-compressed formats
/// (BC7, ASTC, ETC2) use 4x4 blocks; the compressor pads each mip's data
/// out to a full block but the *logical* `mip.width`/`mip.height` can shrink
/// past block boundaries at higher mip levels (e.g. a 1090x1806 mip in a
/// BC7 chain). Uncompressed formats use 1x1 blocks, so the original
/// dimensions pass through unchanged.
fn block_aligned_copy_extent(
    format: ImageFormat,
    mip_w: u32,
    mip_h: u32,
) -> acacia_gpu::api::Extent3d {
    let (block_w, block_h) = format.block_dimensions();
    acacia_gpu::api::Extent3d {
        width: mip_w.div_ceil(block_w) * block_w,
        height: mip_h.div_ceil(block_h) * block_h,
        depth_or_array_layers: 1,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UploadColorSpace {
    Srgb,
    Linear,
}

fn image_wgpu_format(
    format: ImageFormat,
    color_space: UploadColorSpace,
) -> acacia_gpu::api::TextureFormat {
    match (format, color_space) {
        (ImageFormat::Rgba8, UploadColorSpace::Srgb) => {
            acacia_gpu::api::TextureFormat::Rgba8UnormSrgb
        }
        (ImageFormat::Rgba8, UploadColorSpace::Linear) => {
            acacia_gpu::api::TextureFormat::Rgba8Unorm
        }
        (ImageFormat::Bc7, UploadColorSpace::Srgb) => {
            acacia_gpu::api::TextureFormat::Bc7RgbaUnormSrgb
        }
        (ImageFormat::Bc7, UploadColorSpace::Linear) => {
            acacia_gpu::api::TextureFormat::Bc7RgbaUnorm
        }
        (ImageFormat::Astc4x4, UploadColorSpace::Srgb) => acacia_gpu::api::TextureFormat::Astc {
            block: acacia_gpu::api::AstcBlock::B4x4,
            channel: acacia_gpu::api::AstcChannel::UnormSrgb,
        },
        (ImageFormat::Astc4x4, UploadColorSpace::Linear) => acacia_gpu::api::TextureFormat::Astc {
            block: acacia_gpu::api::AstcBlock::B4x4,
            channel: acacia_gpu::api::AstcChannel::Unorm,
        },
        (ImageFormat::Etc2, UploadColorSpace::Srgb) => {
            acacia_gpu::api::TextureFormat::Etc2Rgba8UnormSrgb
        }
        (ImageFormat::Etc2, UploadColorSpace::Linear) => {
            acacia_gpu::api::TextureFormat::Etc2Rgba8Unorm
        }
    }
}

/// Upload an [`Texture`] to the GPU as a 2D texture. Returns the
/// [`TextureHandle`] on success or `None` when the image data isn't yet
/// ready (mip-level missing, format unsupported by adapter, write_mip
/// failure). Exposed for cross-crate atlas uploads (e.g.
/// `acacia_tilemap`'s tileset-atlas upload) that share the same
/// [`SpriteAtlasTextures`] cache.
pub fn upload_image(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    image: &Texture,
) -> Option<TextureHandle> {
    upload_image_inner(gpu, textures, image, UploadColorSpace::Srgb, "sprite_atlas")
}

fn upload_normal_image(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    image: &Texture,
) -> Option<TextureHandle> {
    upload_image_inner(
        gpu,
        textures,
        image,
        UploadColorSpace::Linear,
        "sprite_normal",
    )
}

fn upload_image_inner(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    image: &Texture,
    color_space: UploadColorSpace,
    label_prefix: &str,
) -> Option<TextureHandle> {
    if !image.is_data_complete() {
        return None;
    }

    let texture_format = image_wgpu_format(image.format, color_space);
    let required_usages =
        acacia_gpu::api::TextureUsages::TEXTURE_BINDING | acacia_gpu::api::TextureUsages::COPY_DST;
    if !gpu
        .texture_format_capabilities(texture_format)
        .is_some_and(|capabilities| capabilities.allowed_usages.contains(required_usages))
    {
        return None;
    }

    let label = format!("{label_prefix}_{}x{}", image.width, image.height);
    let handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: &label,
            size: acacia_gpu::api::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            format: texture_format,
            usage: required_usages,
            mip_level_count: image.mip_count(),
            sample_count: 1,
            dimension: acacia_gpu::api::TextureDimension::D2,
        },
    );

    for level in 0..image.mip_count() {
        let mip = image.mip_level(level)?;
        let extent = block_aligned_copy_extent(image.format, mip.width, mip.height);
        if textures
            .write_mip(
                gpu,
                handle,
                level,
                mip.data,
                acacia_gpu::api::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(image.format.bytes_per_row(mip.width)),
                    rows_per_image: Some(image.format.rows_per_image(mip.height)),
                },
                extent,
            )
            .is_err()
        {
            let _ = textures.destroy(handle);
            return None;
        }
    }

    Some(handle)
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
/// already cached. Idempotent — once an atlas has a `TextureHandle` in the
/// cache, subsequent frames skip the upload.
///
/// Runs as an exclusive system because it needs `&mut GpuDevice` (well,
/// `&GpuDevice` from a resource lock) and `&mut TextureStore` in addition
/// to walking the world.
pub fn upload_sprite_atlas_textures_system(world: &mut acacia_ecs::world::World) {
    // Bail out if GPU isn't initialised (headless tests).
    if world.get_resource::<GpuDevice>().is_none() || world.get_resource::<TextureStore>().is_none()
    {
        return;
    }

    // Sprite assets reference their dependencies through `Handle<T>` fields
    // populated by the loader using `Handle::<T>::new(id)` — these are
    // *independent* HandleInner objects, not the server's tracked handles.
    // To observe load completion we have to resolve each dependency through
    // the server's canonical handle table (mirrors `canonical_image_handle`
    // in `acacia-material`).
    let renderer_tid = TypedComponentTypeId::<SpriteRenderer>::of();
    let mut scratch = world
        .remove_resource::<SpriteAtlasUploadScratch>()
        .unwrap_or_default();
    scratch.pending_atlases.clear();
    scratch.pending_normals.clear();
    snapshot_into(world, &mut scratch.sprite_overrides);
    let atlas_cache_present = world.get_resource::<SpriteAtlasTextures>().is_some();
    let normal_cache_present = world.get_resource::<SpriteNormalMapBindings>().is_some();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(renderer_tid.raw()) {
            continue;
        }
        select_for_table(
            &scratch.sprite_overrides,
            table,
            &mut scratch.active_overrides,
        );
        for &entity in table.entities() {
            let Some(renderer) = world.get_component_with_id(entity, renderer_tid) else {
                continue;
            };
            let authored_sprite =
                resolve_effective_sprite(&scratch.active_overrides, world, entity)
                    .unwrap_or_else(|| renderer.sprite.clone());
            let server = world.get_resource::<acacia_loader::AssetServer>();
            let sprite_handle = canonical_handle(server.as_deref(), &authored_sprite);
            let Some(sprite) = sprite_handle.get() else {
                continue;
            };
            let atlas_id = sprite.atlas.id();
            if atlas_id == AssetId::NIL {
                continue;
            }
            if atlas_cache_present {
                if let Some(cache) = world.get_resource::<SpriteAtlasTextures>() {
                    if cache.entries.contains_key(&atlas_id) {
                        upload_sprite_normal_map(
                            server.as_deref(),
                            &sprite,
                            normal_cache_present,
                            world,
                            &mut scratch.pending_normals,
                        );
                        continue;
                    }
                }
            }
            let atlas_already_pending = scratch
                .pending_atlases
                .iter()
                .any(|(id, _)| *id == atlas_id);
            let atlas_handle = canonical_handle(server.as_deref(), &sprite.atlas);
            let Some(atlas) = atlas_handle.get() else {
                upload_sprite_normal_map(
                    server.as_deref(),
                    &sprite,
                    normal_cache_present,
                    world,
                    &mut scratch.pending_normals,
                );
                continue;
            };
            if !atlas_already_pending && atlas.gpu_texture.is_none() {
                if let Some(texture_handle) = atlas.texture.as_ref() {
                    let image_id = texture_handle.id();
                    if image_id != AssetId::NIL {
                        let image_handle = canonical_handle(server.as_deref(), texture_handle);
                        if let Some(image) = image_handle.get() {
                            scratch.pending_atlases.push((atlas_id, image));
                        }
                    }
                }
            }
            upload_sprite_normal_map(
                server.as_deref(),
                &sprite,
                normal_cache_present,
                world,
                &mut scratch.pending_normals,
            );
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
    let mut textures = world
        .remove_resource::<TextureStore>()
        .expect("texture store present");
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
    if normal_cache_present {
        if let Some(cache) = world.get_resource::<SpriteNormalMapBindings>() {
            if cache.get(image_id).is_some() {
                return;
            }
        }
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
    if app
        .world
        .get_resource::<SpriteNormalMapBindings>()
        .is_none()
    {
        app.add_resource(SpriteNormalMapBindings::new());
    }
    if app
        .world
        .get_resource::<SpriteAtlasUploadScratch>()
        .is_none()
    {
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
mod tests {
    use super::*;

    #[test]
    fn rgba8_copy_extent_passes_through_unchanged() {
        let extent = block_aligned_copy_extent(ImageFormat::Rgba8, 1090, 1806);
        assert_eq!(extent.width, 1090);
        assert_eq!(extent.height, 1806);
        assert_eq!(extent.depth_or_array_layers, 1);
    }

    #[test]
    fn normal_upload_uses_linear_texture_formats() {
        assert_eq!(
            image_wgpu_format(ImageFormat::Rgba8, UploadColorSpace::Linear),
            acacia_gpu::api::TextureFormat::Rgba8Unorm
        );
        assert_eq!(
            image_wgpu_format(ImageFormat::Rgba8, UploadColorSpace::Srgb),
            acacia_gpu::api::TextureFormat::Rgba8UnormSrgb
        );
    }

    #[test]
    fn atlas_upload_registration_initializes_normal_bindings() {
        let mut app = App::new();
        register_atlas_upload_system(&mut app);
        assert!(app.world.get_resource::<SpriteAtlasTextures>().is_some());
        assert!(app
            .world
            .get_resource::<SpriteNormalMapBindings>()
            .is_some());
        assert!(app
            .world
            .get_resource::<SpriteAtlasUploadScratch>()
            .is_some());
    }

    #[test]
    fn bc7_copy_extent_rounds_up_to_block_boundary() {
        // Real-world case from a 2180x3612 BC7 atlas: mip 1 = 1090x1806,
        // neither dim is a multiple of 4, so wgpu's write_texture rejects
        // the copy unless we round up.
        let extent = block_aligned_copy_extent(ImageFormat::Bc7, 1090, 1806);
        assert_eq!(extent.width, 1092);
        assert_eq!(extent.height, 1808);
        assert_eq!(extent.width % 4, 0);
        assert_eq!(extent.height % 4, 0);
    }

    #[test]
    fn bc7_copy_extent_below_block_size_rounds_up_to_block() {
        // The smallest mip levels (1x1, 2x2, 3x3) of a BC7 chain all collapse
        // into a single 4x4 block of compressed data.
        for (w, h) in [(1u32, 1u32), (2, 2), (3, 3), (4, 4)] {
            let extent = block_aligned_copy_extent(ImageFormat::Bc7, w, h);
            assert_eq!(extent.width, 4, "w={w}");
            assert_eq!(extent.height, 4, "h={h}");
        }
    }

    #[test]
    fn bc7_copy_extent_already_aligned_passes_through() {
        let extent = block_aligned_copy_extent(ImageFormat::Bc7, 2180, 3612);
        assert_eq!(extent.width, 2180);
        assert_eq!(extent.height, 3612);
    }

    #[test]
    fn astc4x4_and_etc2_use_4x4_blocks() {
        for format in [ImageFormat::Astc4x4, ImageFormat::Etc2] {
            let extent = block_aligned_copy_extent(format, 1090, 1806);
            assert_eq!(extent.width, 1092, "format={format:?}");
            assert_eq!(extent.height, 1808, "format={format:?}");
        }
    }
}
