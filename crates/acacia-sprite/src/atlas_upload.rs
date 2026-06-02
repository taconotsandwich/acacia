//! Sprite-atlas GPU upload bridge.
//!
//! `TextureAtlas.gpu_texture` is logically the bridge between a loaded
//! [`acacia_image::Image`] (the CPU-side pixel buffer the asset server hydrates
//! into the atlas) and a wgpu [`TextureHandle`]. But the atlas asset is shared
//! across the world through an `Arc<TextureAtlas>` (via [`acacia_loader::Handle`]),
//! so we can't mutate the field after load.
//!
//! Instead we keep a side-table resource [`SpriteAtlasTextures`] mapped from
//! `AssetId(TextureAtlas) → TextureHandle`. Each frame an exclusive
//! `Phase::PreRender` system walks every entity with a `SpriteRenderer2D`,
//! resolves the atlas's [`Handle<Image>`], and uploads pending images to the
//! [`TextureStore`] as `Rgba8UnormSrgb`. The collect step in
//! `render_feature::collect_sprites` reads through the resource as a fallback
//! when the atlas's own `gpu_texture` field is `None`, preserving the existing
//! test fixtures that hand-populate the atlas.

use acacia_app::{App, Plugin};
use acacia_core::{AssetId, ComponentTypeId, Resource};
use acacia_ecs::Phase;
use acacia_gpu::{GpuDevice, TextureHandle, TextureStore};
use acacia_image::{Image, ImageFormat};
use acacia_loader::{AssetServer, Handle};
use std::collections::HashMap;

use crate::animation::Animator2D;
use crate::renderer::SpriteRenderer2D;
use crate::sprite_asset::{Sprite, TextureAtlas};

/// Side-table cache mapping `AssetId(TextureAtlas)` to the GPU texture handle
/// produced by the upload bridge. Populated by
/// [`upload_sprite_atlas_textures_system`] in `Phase::PreRender`.
#[derive(Debug, Default)]
pub struct SpriteAtlasTextures {
    entries: HashMap<AssetId, TextureHandle>,
}

impl Resource for SpriteAtlasTextures {}

impl SpriteAtlasTextures {
    pub fn new() -> Self {
        Self::default()
    }

    /// Look up an uploaded atlas texture by asset id. Returns `None` if the
    /// atlas hasn't been uploaded yet (e.g. its `Image` hasn't finished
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
fn block_aligned_copy_extent(format: ImageFormat, mip_w: u32, mip_h: u32) -> wgpu::Extent3d {
    let (block_w, block_h) = format.block_dimensions();
    wgpu::Extent3d {
        width: mip_w.div_ceil(block_w) * block_w,
        height: mip_h.div_ceil(block_h) * block_h,
        depth_or_array_layers: 1,
    }
}

fn image_wgpu_format(format: ImageFormat) -> wgpu::TextureFormat {
    match format {
        ImageFormat::Rgba8 => wgpu::TextureFormat::Rgba8UnormSrgb,
        ImageFormat::Bc7 => wgpu::TextureFormat::Bc7RgbaUnormSrgb,
        ImageFormat::Astc4x4 => wgpu::TextureFormat::Astc {
            block: wgpu::AstcBlock::B4x4,
            channel: wgpu::AstcChannel::UnormSrgb,
        },
        ImageFormat::Etc2 => wgpu::TextureFormat::Etc2Rgba8UnormSrgb,
    }
}

/// Upload an [`Image`] to the GPU as a 2D texture. Returns the
/// [`TextureHandle`] on success or `None` when the image data isn't yet
/// ready (mip-level missing, format unsupported by adapter, write_mip
/// failure). Exposed for cross-crate atlas uploads (e.g.
/// `acacia_tilemap`'s tileset-atlas upload) that share the same
/// [`SpriteAtlasTextures`] cache.
pub fn upload_image(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    image: &Image,
) -> Option<TextureHandle> {
    if !image.is_data_complete() {
        return None;
    }

    let texture_format = image_wgpu_format(image.format);
    if !gpu.features().contains(texture_format.required_features()) {
        return None;
    }

    let label = format!("sprite_atlas_{}x{}", image.width, image.height);
    let handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: &label,
            size: wgpu::Extent3d {
                width: image.width,
                height: image.height,
                depth_or_array_layers: 1,
            },
            format: texture_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            mip_level_count: image.mip_count(),
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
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
                wgpu::TexelCopyBufferLayout {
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

/// `Phase::PreRender` system: walk every entity with a `SpriteRenderer2D`,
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
    let renderer_tid = ComponentTypeId::of::<SpriteRenderer2D>();
    let animator_tid = ComponentTypeId::of::<Animator2D>();
    let mut pending: Vec<(AssetId, std::sync::Arc<Image>)> = Vec::new();
    let cache_present = world.get_resource::<SpriteAtlasTextures>().is_some();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(renderer_tid) {
            continue;
        }
        let has_animator = table.has_component(animator_tid);
        for &entity in table.entities() {
            let Some(renderer) = world.get_component::<SpriteRenderer2D>(entity) else {
                continue;
            };
            let authored_sprite = renderer.sprite.clone();
            let sprite_handle = if has_animator {
                world
                    .get_component::<Animator2D>(entity)
                    .and_then(|animator| animator.current_sprite())
                    .unwrap_or(authored_sprite)
            } else {
                authored_sprite
            };
            let server = world.get_resource::<AssetServer>();
            let sprite_handle = canonical_sprite_handle(server, &sprite_handle);
            let Some(sprite) = sprite_handle.get() else {
                continue;
            };
            let atlas_id = sprite.atlas.id();
            if atlas_id == AssetId::NIL {
                continue;
            }
            if cache_present {
                if let Some(cache) = world.get_resource::<SpriteAtlasTextures>() {
                    if cache.entries.contains_key(&atlas_id) {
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
                None => sprite.atlas.clone(),
            };
            let Some(atlas) = atlas_handle.get() else {
                continue;
            };
            if atlas.gpu_texture.is_some() {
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
    tracing::info!("sprite atlas upload: uploading {} atlas(es)", pending.len());

    // Ensure the cache resource exists before we start writing into it.
    if world.get_resource::<SpriteAtlasTextures>().is_none() {
        world.insert_resource(SpriteAtlasTextures::new());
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

    for (atlas_id, image) in pending {
        if let Some(handle) = upload_image(&gpu, &mut textures, &image) {
            cache.entries.insert(atlas_id, handle);
        }
    }

    world.insert_resource(gpu);
    world.insert_resource(textures);
    world.insert_resource(cache);
}

fn canonical_sprite_handle(
    server: Option<&AssetServer>,
    handle: &Handle<Sprite>,
) -> Handle<Sprite> {
    match server {
        Some(server) => server
            .get_handle::<Sprite>(handle.id())
            .unwrap_or_else(|| server.load::<Sprite>(handle.id())),
        None => handle.clone(),
    }
}

/// Plugin registration helper used by `SpriteRenderPlugin`.
pub(crate) fn register_atlas_upload_system(app: &mut App) {
    if app.world.get_resource::<SpriteAtlasTextures>().is_none() {
        app.add_resource(SpriteAtlasTextures::new());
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
    use acacia_core::AssetId;
    use acacia_loader::loader::{AssetLoader, LoadContext};
    use glam::Vec2;

    struct TestSpriteLoader;

    impl AssetLoader for TestSpriteLoader {
        type Asset = Sprite;

        fn load(
            &self,
            _bytes: &[u8],
            _ctx: &mut LoadContext,
        ) -> Result<Sprite, acacia_loader::AssetError> {
            Ok(Sprite::from_atlas(
                Handle::<TextureAtlas>::new(AssetId::new()),
                crate::Rect2::new(Vec2::ZERO, Vec2::ONE),
                Vec2::splat(0.5),
                100.0,
            ))
        }

        fn extensions(&self) -> &[&str] {
            &["test-sprite"]
        }
    }

    #[test]
    fn canonical_sprite_handle_resolves_bare_handle_from_asset_server() {
        let id = AssetId::new();
        let mut server = AssetServer::new();
        server.register_loader(TestSpriteLoader);
        let loaded = server.load_from_bytes::<Sprite>(id, b"sprite");
        assert!(loaded.get().is_some());

        let bare = Handle::<Sprite>::new(id);
        assert!(bare.get().is_none());

        let resolved = canonical_sprite_handle(Some(&server), &bare);
        assert_eq!(resolved.id(), id);
        assert!(resolved.get().is_some());
    }

    #[test]
    fn rgba8_copy_extent_passes_through_unchanged() {
        let extent = block_aligned_copy_extent(ImageFormat::Rgba8, 1090, 1806);
        assert_eq!(extent.width, 1090);
        assert_eq!(extent.height, 1806);
        assert_eq!(extent.depth_or_array_layers, 1);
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
