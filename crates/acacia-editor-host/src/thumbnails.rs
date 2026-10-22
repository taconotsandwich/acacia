//! Asset preview preparation and caching, independent of the UI image type.
//!
//! Image assets are decoded from their source file and resized to a small
//! preview; every other kind gets a deterministic per-kind solid-color
//! placeholder. Decoded previews are cached keyed by `(asset_id,
//! import_action_sha256)` so a reimport (which changes the action digest)
//! invalidates the entry while plain rename/move (which preserve the id and
//! action identity) reuse it.
//!
//! Decoding stays separate from editor-session mutation. The frontend supplies
//! an image conversion function; the cache retains that image type directly.

use acacia_editor::authoring_source::is_image_path;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use acacia_editor::state::AssetEntry;
use image::GenericImageView;
use image::RgbaImage;

/// Edge length of the square placeholder; decoded previews are fit within this.
const THUMB_SIZE: u32 = 64;
const PREVIEW_MAX_EDGE: u32 = 4096;

pub struct ThumbnailCache<I: Clone> {
    image_from_rgba: fn(RgbaImage) -> I,
    /// Decoded image previews keyed by `(asset_id, import_action_sha256)`.
    images: RefCell<HashMap<(String, String), I>>,
    /// Full-size image previews keyed by `(asset_id, import_action_sha256)`.
    previews: RefCell<HashMap<(String, String), I>>,
    /// Memoized per-kind placeholder swatches keyed by asset kind.
    placeholders: RefCell<HashMap<String, I>>,
    /// GPU-rendered 3D model thumbnails keyed by `(asset_id, import_action_sha256)`.
    /// Produced by the model-thumbnail pipeline and consulted
    /// first by [`Self::thumbnail_for`]; a reimport changes the action digest
    /// and invalidates the entry (evicted lazily by [`Self::retain_renders`]).
    renders: RefCell<HashMap<(String, String), I>>,
}

impl<I: Clone> ThumbnailCache<I> {
    pub fn has_thumbnail(&self, asset: &acacia_editor::state::AssetEntry) -> bool {
        acacia_editor::authoring_source::is_image_path(&asset.path)
            || is_video_asset(&asset.kind, &asset.path)
            || self.has_render(&asset.id, &asset.import_action_sha256)
    }
    pub fn new(image_from_rgba: fn(RgbaImage) -> I) -> Self {
        Self {
            image_from_rgba,
            images: RefCell::new(HashMap::new()),
            previews: RefCell::new(HashMap::new()),
            placeholders: RefCell::new(HashMap::new()),
            renders: RefCell::new(HashMap::new()),
        }
    }

    /// Return a preview for `asset`. Image assets decode their source under
    /// `{project_path}/assets/...`; everything else falls back to a per-kind
    /// placeholder. Always returns a usable image.
    pub fn thumbnail_for(&self, asset: &AssetEntry, project_path: &str) -> I {
        // A GPU-rendered 3D preview, when one exists, wins over the per-kind
        // placeholder for a Mesh/Model row: the render is the real content the
        // browser wants to show. Keyed by `(id, action digest)`, so a reimport
        // falls back to the placeholder until the fresh render lands.
        let render_key = (asset.id.clone(), asset.import_action_sha256.clone());
        if let Some(image) = self.renders.borrow().get(&render_key) {
            return image.clone();
        }
        if is_image_path(&asset.path) {
            let key = (asset.id.clone(), asset.import_action_sha256.clone());
            if let Some(image) = self.images.borrow().get(&key) {
                return image.clone();
            }
            if let Some(pixels) = decode_thumbnail(project_path, &asset.path) {
                let image = (self.image_from_rgba)(pixels);
                self.images.borrow_mut().insert(key, image.clone());
                return image;
            }
        } else if is_video_asset(&asset.kind, &asset.path) {
            // Poster-frame preview: the first decoded frame of the clip, cached
            // under the same `(id, action digest)` key as image previews.
            #[cfg(feature = "editor-package-acacia-video")]
            {
                let key = (asset.id.clone(), asset.import_action_sha256.clone());
                if let Some(image) = self.images.borrow().get(&key) {
                    return image.clone();
                }
                if let Some(pixels) = decode_video_poster(project_path, &asset.path) {
                    let image = (self.image_from_rgba)(pixels);
                    self.images.borrow_mut().insert(key, image.clone());
                    return image;
                }
            }
        }
        self.placeholder_for_kind(&asset.kind)
    }

    /// A preview of the image a package editor embeds as `path`. It is part
    /// of the editor binary and never changes, so its path keys it.
    pub fn embedded_thumbnail(&self, path: &str, bytes: &[u8]) -> I {
        let key = (path.to_string(), String::new());
        if let Some(image) = self.images.borrow().get(&key) {
            return image.clone();
        }
        let Some(pixels) = image::load_from_memory(bytes).ok().and_then(fit_thumbnail) else {
            return self.placeholder_for_kind("Image");
        };
        let image = (self.image_from_rgba)(pixels);
        self.images.borrow_mut().insert(key, image.clone());
        image
    }

    pub fn image_preview_for(&self, asset: &AssetEntry, project_path: &str) -> Option<I> {
        if !is_image_path(&asset.path) {
            return None;
        }
        let key = (asset.id.clone(), asset.import_action_sha256.clone());
        if let Some(image) = self.previews.borrow().get(&key) {
            return Some(image.clone());
        }
        let image = decode_image_preview(project_path, &asset.path)
            .map(self.image_from_rgba)
            .unwrap_or_else(|| self.thumbnail_for(asset, project_path));
        self.previews.borrow_mut().insert(key, image.clone());
        Some(image)
    }

    /// Whether a GPU-rendered thumbnail is cached for `(asset_id,
    /// import_action_sha256)`. The asset sink reads this to decide whether a
    /// Mesh/Model row shows an image (the render) or its kind glyph.
    pub fn has_render(&self, asset_id: &str, import_action_sha256: &str) -> bool {
        self.renders
            .borrow()
            .contains_key(&(asset_id.to_string(), import_action_sha256.to_string()))
    }

    /// Store a freshly rendered 3D thumbnail for `(asset_id, import_action_sha256)`.
    pub fn insert_render(&self, asset_id: &str, import_action_sha256: &str, image: RgbaImage) {
        self.renders.borrow_mut().insert(
            (asset_id.to_string(), import_action_sha256.to_string()),
            (self.image_from_rgba)(image),
        );
    }

    /// Drop cached renders whose `(asset_id, import_action_sha256)` key is not in
    /// `live_keys` — the still-current renderable-model set. Called during queue
    /// refill so a reimported or deleted model does not keep a stale render.
    pub fn retain_renders(&self, live_keys: &HashSet<(String, String)>) {
        self.renders
            .borrow_mut()
            .retain(|key, _| live_keys.contains(key));
    }

    /// Drop every GPU-rendered model thumbnail.
    ///
    /// A render can depend on imported material or texture subassets whose
    /// action digest is not part of the top-level model row's cache key. The
    /// import watcher calls this before refreshing asset-browser surfaces so
    /// those rows immediately fall back to placeholders until recaptured.
    pub fn clear_renders(&self) {
        self.renders.borrow_mut().clear();
    }

    /// Release every cached image before the frontend image context is torn down.
    pub fn clear_all(&self) {
        self.images.borrow_mut().clear();
        self.previews.borrow_mut().clear();
        self.placeholders.borrow_mut().clear();
        self.renders.borrow_mut().clear();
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
        self.placeholders
            .borrow_mut()
            .insert(kind.to_string(), image.clone());
        image
    }
}

fn decode_thumbnail(project_path: &str, asset_path: &str) -> Option<RgbaImage> {
    let source = asset_path.split('#').next().unwrap_or(asset_path);
    let full = project_asset_source_path(project_path, source);
    fit_thumbnail(image::open(&full).ok()?)
}

fn fit_thumbnail(decoded: image::DynamicImage) -> Option<RgbaImage> {
    let thumb = decoded.thumbnail(THUMB_SIZE, THUMB_SIZE).to_rgba8();
    let (width, height) = (thumb.width(), thumb.height());
    if width == 0 || height == 0 {
        return None;
    }
    Some(thumb)
}

fn decode_image_preview(project_path: &str, asset_path: &str) -> Option<RgbaImage> {
    let source = asset_path.split('#').next().unwrap_or(asset_path);
    let full = project_asset_source_path(project_path, source);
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
    Some(rgba)
}

/// Whether `asset` is a video clip whose poster frame can be decoded: the
/// importer-assigned `VideoClip` kind, or an FFmpeg-supported project video
/// extension before the asset DB has stamped the kind.
///
/// GIF belongs here because the video importer turns author animation into the
/// canonical clip profile before any runtime decoder sees it.
pub fn is_video_asset(kind: &str, path: &str) -> bool {
    if kind == "acacia.video.videoclip" {
        return true;
    }
    let path = path.split('#').next().unwrap_or(path);
    path.rsplit('.')
        .next()
        .map(str::to_ascii_lowercase)
        .is_some_and(|extension| is_video_extension(&extension))
}

/// FFmpeg's reach, not the engine's: `VIDEO_LOADER_EXTENSIONS` names the three
/// containers a *player* can open, and a thumbnail is decoded by
/// `acacia-video-ffmpeg`, which reads every format the importer accepts.
#[cfg(feature = "editor-package-acacia-video")]
fn is_video_extension(extension: &str) -> bool {
    acacia_video::IMPORTABLE_VIDEO_EXTENSIONS.contains(&extension)
}

#[cfg(not(feature = "editor-package-acacia-video"))]
fn is_video_extension(extension: &str) -> bool {
    matches!(
        extension,
        "avi"
            | "flv"
            | "gif"
            | "m2ts"
            | "m4v"
            | "mkv"
            | "mov"
            | "mp4"
            | "mpeg"
            | "mpg"
            | "ogv"
            | "webm"
            | "wmv"
    )
}

/// Decode a clip's first frame through FFmpeg into a clamped thumbnail.
#[cfg(feature = "editor-package-acacia-video")]
fn decode_video_poster(project_path: &str, asset_path: &str) -> Option<RgbaImage> {
    let source = asset_path.split('#').next().unwrap_or(asset_path);
    let full = project_asset_source_path(project_path, source);
    let frame = acacia_video_ffmpeg::poster_frame_from_path(&full).ok()?;
    if frame.width == 0 || frame.height == 0 {
        return None;
    }
    let rgba = frame.to_rgba8().ok()?;
    let poster = image::RgbaImage::from_raw(frame.width, frame.height, rgba)?;
    let thumb = image::DynamicImage::ImageRgba8(poster)
        .thumbnail(THUMB_SIZE, THUMB_SIZE)
        .to_rgba8();
    let (width, height) = (thumb.width(), thumb.height());
    if width == 0 || height == 0 {
        return None;
    }
    Some(thumb)
}

fn project_asset_source_path(project_path: &str, source: &str) -> std::path::PathBuf {
    let source = source.strip_prefix("assets/").unwrap_or(source);
    Path::new(project_path).join("assets").join(source)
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
mod tests;
