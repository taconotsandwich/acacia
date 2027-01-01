//! Asset preview preparation and caching, independent of the UI image type.
//!
//! Image assets, and the assets a linked package decoder claims, are decoded
//! from their source file and resized to a small preview; every other kind
//! gets a deterministic per-kind solid-color placeholder. Decoded previews are
//! cached keyed by `(asset_id, import_action_sha256)` so a reimport (which
//! changes the action digest) invalidates the entry while plain rename/move
//! (which preserve the id and action identity) reuse it. Each cache holds a set
//! number of bytes of pixels and lets go of the least recently used images past
//! it, so a session that browses a large project does not keep every image.
//!
//! Decoding stays separate from editor-session mutation. The frontend supplies
//! an image conversion function; the cache retains that image type directly.

use acacia_editor::authoring_source::is_image_path;
use acacia_editor::package::thumbnail_decoder;
pub(crate) use acacia_editor::thumbnails::project_asset_source_path;
use acacia_editor::thumbnails::{
    DecodedThumbnail, THUMBNAIL_MAX_EDGE, decode_image_thumbnail, decode_package_thumbnail, fit_thumbnail,
};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use acacia_editor::state::AssetEntry;
use image::GenericImageView;
use image::RgbaImage;

use crate::image_cache::ImageCache;
use crate::model_assets::ThumbnailKey;

/// Edge length of the square placeholder; decoded previews are fit within this.
const THUMB_SIZE: u32 = THUMBNAIL_MAX_EDGE;
const PREVIEW_MAX_EDGE: u32 = 4096;

/// Pixels each cache holds. A decoded thumbnail takes at most 16 KiB and a
/// model render 64 KiB, so either cache holds thousands of tiles, many more
/// than a browser shows at once.
const THUMBNAIL_BYTES: usize = 64 * 1024 * 1024;
const RENDER_BYTES: usize = 128 * 1024 * 1024;
/// Four previews of the largest size, [`PREVIEW_MAX_EDGE`] on both edges.
const PREVIEW_BYTES: usize = 256 * 1024 * 1024;

#[derive(Clone)]
struct CachedThumbnail<I> {
    image: I,
    /// The pixel size of the asset itself. An image embedded in the editor
    /// is no asset and has none.
    source_size: Option<(u32, u32)>,
}

struct RawImagePreview {
    asset_id: String,
    import_action_sha256: String,
    source_dimensions: (u32, u32),
    pixels: RgbaImage,
}

#[derive(Clone)]
struct CachedImagePreview<I> {
    import_action_sha256: String,
    guide_signature: String,
    image: I,
}

pub struct ThumbnailCache<I: Clone> {
    image_from_rgba: fn(RgbaImage) -> I,
    /// Decoded image previews keyed by `(asset_id, import_action_sha256)`.
    images: RefCell<ImageCache<ThumbnailKey, CachedThumbnail<I>>>,
    /// Raw decoded preview pixels retained only for the asset shown last.
    last_raw_preview: RefCell<Option<RawImagePreview>>,
    /// Full-size image previews keyed by `asset_id`; a new action digest or
    /// guide signature replaces that asset's older preview.
    previews: RefCell<ImageCache<String, CachedImagePreview<I>>>,
    /// Memoized per-kind placeholder swatches keyed by asset kind.
    placeholders: RefCell<HashMap<String, I>>,
    /// GPU-rendered 3D model thumbnails keyed by `(asset_id, import_action_sha256)`.
    /// Produced by the model-thumbnail pipeline and consulted
    /// first by [`Self::thumbnail_for`]; a reimport changes the action digest
    /// and invalidates the entry (evicted lazily by [`Self::retain_renders`]).
    renders: RefCell<ImageCache<ThumbnailKey, I>>,
    /// Renders the cache let go of. The pipeline draws one again only once
    /// something shows its model, so a project with more models than the
    /// cache holds does not draw them in turns forever.
    dropped_renders: RefCell<HashSet<ThumbnailKey>>,
    /// The dropped renders something asked for since.
    renders_asked_again: RefCell<HashSet<ThumbnailKey>>,
}

impl<I: Clone> ThumbnailCache<I> {
    pub fn has_thumbnail(&self, asset: &acacia_editor::state::AssetEntry) -> bool {
        acacia_editor::authoring_source::is_image_path(&asset.path)
            || thumbnail_decoder(&asset.kind, &asset.path).is_some()
            || self.has_render(&asset.id, &asset.import_action_sha256)
    }

    pub fn new(image_from_rgba: fn(RgbaImage) -> I) -> Self {
        Self::with_render_limit(image_from_rgba, RENDER_BYTES)
    }

    fn with_render_limit(image_from_rgba: fn(RgbaImage) -> I, render_bytes: usize) -> Self {
        Self {
            image_from_rgba,
            images: RefCell::new(ImageCache::new(THUMBNAIL_BYTES)),
            last_raw_preview: RefCell::new(None),
            previews: RefCell::new(ImageCache::new(PREVIEW_BYTES)),
            placeholders: RefCell::new(HashMap::new()),
            renders: RefCell::new(ImageCache::new(render_bytes)),
            dropped_renders: RefCell::new(HashSet::new()),
            renders_asked_again: RefCell::new(HashSet::new()),
        }
    }

    /// Return a preview for `asset`. Image assets, and assets a package
    /// decoder claims, decode their source under `{project_path}/assets/...`;
    /// everything else falls back to a per-kind placeholder. Always returns a
    /// usable image.
    pub fn thumbnail_for(&self, asset: &AssetEntry, project_path: &str) -> I {
        // A GPU-rendered 3D preview, when one exists, wins over the per-kind
        // placeholder for a Mesh/Model row: the render is the real content the
        // browser wants to show. Keyed by `(id, action digest)`, so a reimport
        // falls back to the placeholder until the fresh render lands.
        if let Some(image) = self.render_for(&asset.id, &asset.import_action_sha256) {
            return image;
        }
        if let Ok(Some(decoded)) = self.decoded_preview_for(asset, project_path) {
            return decoded.image;
        }
        self.placeholder_for_kind(&asset.kind)
    }

    /// Return the asset's own pixel size and cached decoded thumbnail for an
    /// image asset or an asset claimed by a linked package decoder, decoding
    /// and caching on demand. Returns `Ok(None)` when neither applies.
    pub fn decoded_preview_for(
        &self,
        asset: &AssetEntry,
        project_path: &str,
    ) -> Result<Option<DecodedThumbnail<I>>, String> {
        let decoder = thumbnail_decoder(&asset.kind, &asset.path);
        if !is_image_path(&asset.path) && decoder.is_none() {
            return Ok(None);
        }
        let key = (asset.id.clone(), asset.import_action_sha256.clone());
        if let Some(CachedThumbnail {
            image,
            source_size: Some(source_size),
        }) = self.images.borrow_mut().get(&key)
        {
            return Ok(Some(DecodedThumbnail { source_size, image }));
        }
        let decoded = if is_image_path(&asset.path) {
            Some(decode_image_thumbnail(project_path, &asset.path)?)
        } else {
            decoder.and_then(|decoder| decode_package_thumbnail(decoder, project_path, &asset.path))
        };
        let Some(DecodedThumbnail { source_size, image }) = decoded else {
            return Ok(None);
        };
        let image = self.keep_thumbnail(key, image, Some(source_size));
        Ok(Some(DecodedThumbnail { source_size, image }))
    }

    fn keep_thumbnail(&self, key: ThumbnailKey, pixels: RgbaImage, source_size: Option<(u32, u32)>) -> I {
        let bytes = pixels.as_raw().len();
        let image = (self.image_from_rgba)(pixels);
        let thumbnail = CachedThumbnail {
            image: image.clone(),
            source_size,
        };
        self.images.borrow_mut().insert(key, thumbnail, bytes);
        image
    }

    /// A preview of the image a package editor embeds as `path`. It is part
    /// of the editor binary and never changes, so its path keys it.
    pub fn embedded_thumbnail(&self, path: &str, bytes: &[u8]) -> I {
        let key = (path.to_string(), String::new());
        if let Some(thumbnail) = self.images.borrow_mut().get(&key) {
            return thumbnail.image;
        }
        let Some(pixels) = image::load_from_memory(bytes).ok().and_then(fit_thumbnail) else {
            return self.placeholder_for_kind("Image");
        };
        self.keep_thumbnail(key, pixels, None)
    }

    pub fn image_preview_for(&self, asset: &AssetEntry, project_path: &str) -> Option<I> {
        if !is_image_path(&asset.path) {
            return None;
        }
        let guides = crate::sprite_preview::parse_sprite_preview_guides(asset);
        let signature = guides.map_or_else(String::new, |g| g.signature());
        if let Some(entry) = self.previews.borrow_mut().get(&asset.id)
            && entry.import_action_sha256 == asset.import_action_sha256
            && entry.guide_signature == signature
        {
            return Some(entry.image);
        }
        let decoded = {
            let borrowed = self.last_raw_preview.borrow();
            borrowed
                .as_ref()
                .filter(|raw| raw.asset_id == asset.id && raw.import_action_sha256 == asset.import_action_sha256)
                .map(|raw| (raw.pixels.clone(), raw.source_dimensions))
        }
        .or_else(|| {
            decode_image_preview(project_path, &asset.path).inspect(|(rgba, source_dimensions)| {
                *self.last_raw_preview.borrow_mut() = Some(RawImagePreview {
                    asset_id: asset.id.clone(),
                    import_action_sha256: asset.import_action_sha256.clone(),
                    source_dimensions: *source_dimensions,
                    pixels: rgba.clone(),
                });
            })
        });
        // An image that does not decode shows its placeholder, whose pixels
        // the placeholders hold.
        let (image, bytes) = decoded
            .map(|(mut rgba, source_dimensions)| {
                if let Some(guides) = guides {
                    crate::sprite_preview::paint_sprite_preview_guides(&mut rgba, source_dimensions, guides);
                }
                let bytes = rgba.as_raw().len();
                ((self.image_from_rgba)(rgba), bytes)
            })
            .unwrap_or_else(|| (self.thumbnail_for(asset, project_path), 0));
        self.previews.borrow_mut().insert(
            asset.id.clone(),
            CachedImagePreview {
                import_action_sha256: asset.import_action_sha256.clone(),
                guide_signature: signature,
                image: image.clone(),
            },
            bytes,
        );
        Some(image)
    }

    /// Whether a GPU-rendered thumbnail is cached for `(asset_id,
    /// import_action_sha256)`. The asset sink reads this to decide whether a
    /// Mesh/Model row shows an image (the render) or its kind glyph. Asking for
    /// a render the cache let go of has the pipeline draw it again.
    pub fn has_render(&self, asset_id: &str, import_action_sha256: &str) -> bool {
        let key = (asset_id.to_string(), import_action_sha256.to_string());
        let held = self.renders.borrow().contains(&key);
        if !held && self.dropped_renders.borrow_mut().remove(&key) {
            self.renders_asked_again.borrow_mut().insert(key);
        }
        held
    }

    /// Return the cached GPU-rendered 3D thumbnail for `(asset_id,
    /// import_action_sha256)`, if one exists.
    pub fn render_for(&self, asset_id: &str, import_action_sha256: &str) -> Option<I> {
        self.renders
            .borrow_mut()
            .get(&(asset_id.to_string(), import_action_sha256.to_string()))
    }

    /// Store a freshly rendered 3D thumbnail for `(asset_id, import_action_sha256)`.
    pub fn insert_render(&self, asset_id: &str, import_action_sha256: &str, image: RgbaImage) {
        let key = (asset_id.to_string(), import_action_sha256.to_string());
        let bytes = image.as_raw().len();
        let mut dropped = self.dropped_renders.borrow_mut();
        dropped.remove(&key);
        dropped.extend(
            self.renders
                .borrow_mut()
                .insert(key, (self.image_from_rgba)(image), bytes),
        );
    }

    /// The renders the cache let go of that something asked for since the
    /// last call, for the model-thumbnail pipeline to draw again.
    pub(crate) fn take_renders_asked_again(&self) -> HashSet<ThumbnailKey> {
        self.renders_asked_again.take()
    }

    /// Drop cached renders whose `(asset_id, import_action_sha256)` key is not in
    /// `live_keys` — the still-current renderable-model set. Called during queue
    /// refill so a reimported or deleted model does not keep a stale render.
    pub fn retain_renders(&self, live_keys: &HashSet<ThumbnailKey>) {
        self.renders.borrow_mut().retain(|key| live_keys.contains(key));
        self.dropped_renders.borrow_mut().retain(|key| live_keys.contains(key));
    }

    /// Drop every GPU-rendered model thumbnail.
    ///
    /// A render can depend on imported material or texture subassets whose
    /// action digest is not part of the top-level model row's cache key. The
    /// import watcher calls this before refreshing asset-browser surfaces so
    /// those rows immediately fall back to placeholders until recaptured.
    pub fn clear_renders(&self) {
        self.renders.borrow_mut().clear();
        self.dropped_renders.borrow_mut().clear();
        self.renders_asked_again.borrow_mut().clear();
    }

    /// Release every cached image before the frontend image context is torn down.
    pub fn clear_all(&self) {
        self.images.borrow_mut().clear();
        *self.last_raw_preview.borrow_mut() = None;
        self.previews.borrow_mut().clear();
        self.placeholders.borrow_mut().clear();
        self.clear_renders();
    }

    fn placeholder_for_kind(&self, kind: &str) -> I {
        if let Some(image) = self.placeholders.borrow().get(kind) {
            return image.clone();
        }
        let image = (self.image_from_rgba)(RgbaImage::from_pixel(
            THUMB_SIZE,
            THUMB_SIZE,
            image::Rgba(placeholder_color(kind)),
        ));
        self.placeholders.borrow_mut().insert(kind.to_string(), image.clone());
        image
    }
}

fn decode_image_preview(project_path: &str, asset_path: &str) -> Option<(RgbaImage, (u32, u32))> {
    let full = project_asset_source_path(project_path, asset_path);
    let decoded = image::open(&full).ok()?;
    let (width, height) = decoded.dimensions();
    if width == 0 || height == 0 {
        return None;
    }
    let rgba = if width > PREVIEW_MAX_EDGE || height > PREVIEW_MAX_EDGE {
        decoded
            .resize(
                PREVIEW_MAX_EDGE,
                PREVIEW_MAX_EDGE,
                image::imageops::FilterType::Triangle,
            )
            .to_rgba8()
    } else {
        decoded.to_rgba8()
    };
    Some((rgba, (width, height)))
}

/// A stable color per asset kind so placeholders read as distinct categories.
fn placeholder_color(kind: &str) -> [u8; 4] {
    match kind {
        "acacia.image.texture" | "acacia.render2d.sprite" | "Image" => [0x4a, 0x6f, 0xa5, 0xff],
        "acacia.mesh.mesh" | "acacia.asset.model" => [0x6f, 0xa5, 0x4a, 0xff],
        "Material" => [0xa5, 0x6f, 0x4a, 0xff],
        "acacia.shader.shader" => [0x8a, 0x4a, 0xa5, 0xff],
        "Audio" | "acacia.audio.audioclip" => [0xa5, 0x4a, 0x6f, 0xff],
        "Video" | "acacia.video.videoclip" => [0xa5, 0x4a, 0xa5, 0xff],
        "acacia.node.nodeasset" => [0x4a, 0xa5, 0xa5, 0xff],
        "acacia.asset.script" => [0xa5, 0xa5, 0x4a, 0xff],
        _ => [0x55, 0x55, 0x55, 0xff],
    }
}

#[cfg(test)]
#[path = "tests/thumbnails/mod.rs"]
pub(crate) mod tests;
