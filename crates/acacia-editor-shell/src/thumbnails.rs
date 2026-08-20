//! Shell-side thumbnail cache for the asset browser.
//!
//! Image assets are decoded from their source file and resized to a small
//! preview; every other kind gets a deterministic per-kind solid-color
//! placeholder. Decoded previews are cached keyed by `(asset_id,
//! import_action_sha256)` so a reimport (which changes the action digest)
//! invalidates the entry while plain rename/move (which preserve the id and
//! action identity) reuse it.
//!
//! Thumbnails live only here, never on the editor snapshot/state, so those stay
//! `PartialEq`-clean. Decoding runs in the shell sync layer and remains separate
//! from editor-session mutation.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;

use acacia_editor::state::AssetEntry;
use image::GenericImageView;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// Edge length of the square placeholder; decoded previews are fit within this.
const THUMB_SIZE: u32 = 64;
const PREVIEW_MAX_EDGE: u32 = 4096;

pub struct ThumbnailCache {
    /// Decoded image previews keyed by `(asset_id, import_action_sha256)`.
    images: RefCell<HashMap<(String, String), Image>>,
    /// Full-size image previews keyed by `(asset_id, import_action_sha256)`.
    previews: RefCell<HashMap<(String, String), Image>>,
    /// Memoized per-kind placeholder swatches keyed by asset kind.
    placeholders: RefCell<HashMap<String, Image>>,
    /// GPU-rendered 3D model thumbnails keyed by `(asset_id, import_action_sha256)`.
    /// Produced off the render timer by the shell's model-thumbnail pipeline and consulted
    /// first by [`Self::thumbnail_for`]; a reimport changes the action digest
    /// and invalidates the entry (evicted lazily by [`Self::retain_renders`]).
    renders: RefCell<HashMap<(String, String), Image>>,
}

impl ThumbnailCache {
    pub(crate) fn new() -> Self {
        Self {
            images: RefCell::new(HashMap::new()),
            previews: RefCell::new(HashMap::new()),
            placeholders: RefCell::new(HashMap::new()),
            renders: RefCell::new(HashMap::new()),
        }
    }

    /// Return a preview for `asset`. Image assets decode their source under
    /// `{project_path}/assets/...`; everything else falls back to a per-kind
    /// placeholder. Always returns a usable image.
    pub fn thumbnail_for(&self, asset: &AssetEntry, project_path: &str) -> Image {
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
            if let Some(image) = decode_thumbnail(project_path, &asset.path) {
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
                if let Some(image) = decode_video_poster(project_path, &asset.path) {
                    self.images.borrow_mut().insert(key, image.clone());
                    return image;
                }
            }
        }
        self.placeholder_for_kind(&asset.kind)
    }

    pub fn image_preview_for(&self, asset: &AssetEntry, project_path: &str) -> Option<Image> {
        if !is_image_path(&asset.path) {
            return None;
        }
        let key = (asset.id.clone(), asset.import_action_sha256.clone());
        if let Some(image) = self.previews.borrow().get(&key) {
            return Some(image.clone());
        }
        let image = decode_image_preview(project_path, &asset.path)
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
    pub fn insert_render(&self, asset_id: &str, import_action_sha256: &str, image: Image) {
        self.renders.borrow_mut().insert(
            (asset_id.to_string(), import_action_sha256.to_string()),
            image,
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

    /// Release every cached Slint image before UI thread-local teardown.
    pub fn clear_all(&self) {
        self.images.borrow_mut().clear();
        self.previews.borrow_mut().clear();
        self.placeholders.borrow_mut().clear();
        self.renders.borrow_mut().clear();
    }

    fn placeholder_for_kind(&self, kind: &str) -> Image {
        if let Some(image) = self.placeholders.borrow().get(kind) {
            return image.clone();
        }
        let image = solid_swatch(placeholder_color(kind));
        self.placeholders
            .borrow_mut()
            .insert(kind.to_string(), image.clone());
        image
    }
}

#[cfg(test)]
impl Default for ThumbnailCache {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether `path` names a decodable image (matches the workspace `image`
/// features). The subasset fragment, if any, is ignored.
pub(crate) fn is_image_path(path: &str) -> bool {
    let path = path.split('#').next().unwrap_or(path);
    matches!(
        path.rsplit('.')
            .next()
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("png" | "jpg" | "jpeg" | "tga" | "bmp" | "hdr" | "exr")
    )
}

fn decode_thumbnail(project_path: &str, asset_path: &str) -> Option<Image> {
    let source = asset_path.split('#').next().unwrap_or(asset_path);
    let full = project_asset_source_path(project_path, source);
    let decoded = image::open(&full).ok()?;
    let thumb = decoded.thumbnail(THUMB_SIZE, THUMB_SIZE).to_rgba8();
    let (width, height) = (thumb.width(), thumb.height());
    if width == 0 || height == 0 {
        return None;
    }
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(thumb.as_raw(), width, height);
    Some(Image::from_rgba8(buffer))
}

fn decode_image_preview(project_path: &str, asset_path: &str) -> Option<Image> {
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
    let (width, height) = (rgba.width(), rgba.height());
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(rgba.as_raw(), width, height);
    Some(Image::from_rgba8(buffer))
}

/// Whether `asset` is a video clip whose poster frame can be decoded: the
/// importer-assigned `VideoClip` kind, or an FFmpeg-supported project video
/// extension before the asset DB has stamped the kind.
///
/// This intentionally differs from the inspector's clip-preview gate on `.gif`:
/// a `.gif` is owned by the image importer (its kind resolves to `Sprite`, never
/// `VideoClip`), so the inspector treats it as an image, but `is_image_path`
/// excludes `.gif`, so admitting it here gives an animated GIF a first-frame
/// poster thumbnail instead of a bare glyph.
pub(crate) fn is_video_asset(kind: &str, path: &str) -> bool {
    if kind == "acacia.video.videoclip" {
        return true;
    }
    let path = path.split('#').next().unwrap_or(path);
    path.rsplit('.')
        .next()
        .map(str::to_ascii_lowercase)
        .is_some_and(|extension| is_video_extension(&extension))
}

#[cfg(feature = "editor-package-acacia-video")]
fn is_video_extension(extension: &str) -> bool {
    acacia_video::VIDEO_LOADER_EXTENSIONS.contains(&extension)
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
fn decode_video_poster(project_path: &str, asset_path: &str) -> Option<Image> {
    let source = asset_path.split('#').next().unwrap_or(asset_path);
    let full = project_asset_source_path(project_path, source);
    let frame = acacia_video::VideoClip::poster_frame_from_path(&full).ok()?;
    if frame.width == 0
        || frame.height == 0
        || frame.rgba.len() != (frame.width as usize) * (frame.height as usize) * 4
    {
        return None;
    }
    let poster = image::RgbaImage::from_raw(frame.width, frame.height, frame.rgba.clone())?;
    let thumb = image::DynamicImage::ImageRgba8(poster)
        .thumbnail(THUMB_SIZE, THUMB_SIZE)
        .to_rgba8();
    let (width, height) = (thumb.width(), thumb.height());
    if width == 0 || height == 0 {
        return None;
    }
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(thumb.as_raw(), width, height);
    Some(Image::from_rgba8(buffer))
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

fn solid_swatch(rgba: [u8; 4]) -> Image {
    let mut bytes = Vec::with_capacity((THUMB_SIZE * THUMB_SIZE * 4) as usize);
    for _ in 0..(THUMB_SIZE * THUMB_SIZE) {
        bytes.extend_from_slice(&rgba);
    }
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&bytes, THUMB_SIZE, THUMB_SIZE);
    Image::from_rgba8(buffer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn unique_temp_dir() -> PathBuf {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("acacia_thumb_test_{}_{}", std::process::id(), n))
    }

    #[test]
    fn is_image_path_matches_supported_extensions() {
        assert!(is_image_path("textures/hero.png"));
        assert!(is_image_path("ui/buttons/ok.JPG"));
        assert!(!is_image_path("model.glb#mesh/Main"));
        assert!(!is_image_path("audio/step.wav"));
        assert!(is_image_path("a/b.exr"));
    }

    #[test]
    fn decodes_image_asset_into_a_clamped_thumbnail() {
        let project = unique_temp_dir();
        let dir = project.join("assets").join("textures");
        std::fs::create_dir_all(&dir).unwrap();
        let mut img = image::RgbaImage::new(200, 100);
        for pixel in img.pixels_mut() {
            *pixel = image::Rgba([255, 0, 0, 255]);
        }
        img.save(dir.join("red.png")).unwrap();

        let cache = ThumbnailCache::default();
        let asset = AssetEntry::new(
            "id1",
            "red.png",
            "acacia.image.texture",
            "assets/textures/red.png",
        )
        .with_import_action_sha256("fp1");
        let thumb = cache.thumbnail_for(&asset, project.to_str().unwrap());
        // Aspect-preserving fit within 64x64: width clamps to 64, height to 32.
        assert!(thumb.size().width > 0 && thumb.size().width <= THUMB_SIZE);
        assert!(thumb.size().height > 0 && thumb.size().height <= THUMB_SIZE);
        // Second call is served from cache (same action-digest key).
        let again = cache.thumbnail_for(&asset, project.to_str().unwrap());
        assert_eq!(again.size().width, thumb.size().width);

        std::fs::remove_dir_all(&project).ok();
    }

    #[test]
    fn missing_image_source_falls_back_to_placeholder() {
        let cache = ThumbnailCache::default();
        let asset = AssetEntry::new(
            "id2",
            "gone.png",
            "acacia.image.texture",
            "textures/gone.png",
        );
        let thumb = cache.thumbnail_for(&asset, "/nonexistent/project");
        assert_eq!(thumb.size().width, THUMB_SIZE);
        assert_eq!(thumb.size().height, THUMB_SIZE);
    }

    #[test]
    fn placeholder_is_square_for_any_kind() {
        let cache = ThumbnailCache::default();
        for kind in [
            "acacia.mesh.mesh",
            "Audio",
            "acacia.asset.script",
            "Totally Unknown",
        ] {
            let asset = AssetEntry::new("id", "x", kind, "x.bin");
            let thumb = cache.thumbnail_for(&asset, "/unused");
            assert_eq!(thumb.size().width, THUMB_SIZE);
            assert_eq!(thumb.size().height, THUMB_SIZE);
        }
    }

    #[test]
    fn is_video_asset_matches_kind_and_container_extensions() {
        assert!(is_video_asset("acacia.video.videoclip", "videos/intro.avi"));
        assert!(is_video_asset(
            "acacia.video.videoclip",
            "videos/intro.cache"
        ));
        assert!(is_video_asset("Unknown", "clips/loop.GIF"));
        assert!(is_video_asset("Unknown", "footage/scene.avi"));
        assert!(is_video_asset("Unknown", "footage/scene.MP4"));
        assert!(is_video_asset("Unknown", "footage/scene.mkv"));
        assert!(!is_video_asset("acacia.image.texture", "textures/hero.png"));
        assert!(!is_video_asset("acacia.mesh.mesh", "model.glb#mesh/Main"));
    }

    /// A single-frame GIF, larger than the thumbnail box, so the poster decode
    /// downscales to a deterministic non-square (and thus non-placeholder) size.
    fn poster_gif() -> Vec<u8> {
        use image::codecs::gif::{GifEncoder, Repeat};
        use image::{Delay, Frame, Rgba, RgbaImage};
        let mut bytes = Vec::new();
        {
            let mut encoder = GifEncoder::new(&mut bytes);
            encoder.set_repeat(Repeat::Infinite).unwrap();
            let image = RgbaImage::from_pixel(128, 64, Rgba([200, 100, 50, 255]));
            let frame = Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(100, 1));
            encoder.encode_frame(frame).unwrap();
        }
        bytes
    }

    #[cfg(feature = "editor-package-acacia-video")]
    #[test]
    fn decodes_video_poster_frame_into_a_clamped_thumbnail() {
        let project = unique_temp_dir();
        let dir = project.join("assets").join("videos");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("intro.gif"), poster_gif()).unwrap();

        let cache = ThumbnailCache::default();
        let asset = AssetEntry::new(
            "vid1",
            "intro.gif",
            "acacia.video.videoclip",
            "videos/intro.gif",
        )
        .with_import_action_sha256("fp1");
        let thumb = cache.thumbnail_for(&asset, project.to_str().unwrap());
        // 128x64 fit within 64x64 -> 64x32: a real decode, not the 64x64 swatch.
        assert!(thumb.size().width > 0 && thumb.size().width <= THUMB_SIZE);
        assert!(thumb.size().height > 0 && thumb.size().height <= THUMB_SIZE);
        assert!(thumb.size().width != THUMB_SIZE || thumb.size().height != THUMB_SIZE);
        // Second call is served from the image cache (same action-digest key).
        let again = cache.thumbnail_for(&asset, project.to_str().unwrap());
        assert_eq!(again.size().width, thumb.size().width);
        assert_eq!(again.size().height, thumb.size().height);

        std::fs::remove_dir_all(&project).ok();
    }

    #[test]
    fn missing_video_source_falls_back_to_placeholder() {
        let cache = ThumbnailCache::default();
        let asset = AssetEntry::new(
            "vid2",
            "gone.avi",
            "acacia.video.videoclip",
            "videos/gone.avi",
        );
        let thumb = cache.thumbnail_for(&asset, "/nonexistent/project");
        assert_eq!(thumb.size().width, THUMB_SIZE);
        assert_eq!(thumb.size().height, THUMB_SIZE);
    }

    #[test]
    fn cached_render_wins_over_a_model_placeholder() {
        let cache = ThumbnailCache::default();
        let asset = AssetEntry::new("model-1", "hero", "acacia.asset.model", "assets/hero.fbx")
            .with_import_action_sha256("fp1");

        // No render yet: a Model row falls back to the per-kind placeholder swatch.
        assert!(!cache.has_render(&asset.id, &asset.import_action_sha256));
        let placeholder = cache.thumbnail_for(&asset, "/unused");
        assert_eq!(placeholder.size().width, THUMB_SIZE);

        // Once a render is inserted, `thumbnail_for` returns it (a distinct 96x96
        // image here) instead of the 64x64 swatch.
        let render = solid_swatch_sized([10, 20, 30, 255], 96);
        cache.insert_render(&asset.id, &asset.import_action_sha256, render);
        assert!(cache.has_render(&asset.id, &asset.import_action_sha256));
        let shown = cache.thumbnail_for(&asset, "/unused");
        assert_eq!(shown.size().width, 96);
        assert_eq!(shown.size().height, 96);
    }

    #[test]
    fn a_reimport_action_sha256_change_misses_the_stale_render() {
        let cache = ThumbnailCache::default();
        cache.insert_render("model-1", "fp1", solid_swatch_sized([1, 2, 3, 255], 96));

        // The row now carries a new action digest (a reimport): the old render is a
        // miss, so the browser shows the placeholder until the new render lands.
        let reimported =
            AssetEntry::new("model-1", "hero", "acacia.asset.model", "assets/hero.fbx")
                .with_import_action_sha256("fp2");
        assert!(!cache.has_render(&reimported.id, &reimported.import_action_sha256));
        let shown = cache.thumbnail_for(&reimported, "/unused");
        assert_eq!(shown.size().width, THUMB_SIZE);
    }

    #[test]
    fn retain_renders_evicts_keys_outside_the_live_set() {
        let cache = ThumbnailCache::default();
        cache.insert_render("keep", "fp", solid_swatch_sized([0, 0, 0, 255], 96));
        cache.insert_render("drop", "fp", solid_swatch_sized([0, 0, 0, 255], 96));

        let mut live = HashSet::new();
        live.insert(("keep".to_string(), "fp".to_string()));
        cache.retain_renders(&live);

        assert!(cache.has_render("keep", "fp"));
        assert!(!cache.has_render("drop", "fp"));
    }

    #[test]
    fn clearing_renders_evicts_dependency_stale_model_thumbnails() {
        let cache = ThumbnailCache::default();
        cache.insert_render("model-1", "same-fp", solid_swatch_sized([0, 0, 0, 255], 96));
        cache.insert_render("model-2", "same-fp", solid_swatch_sized([0, 0, 0, 255], 96));

        cache.clear_renders();

        assert!(!cache.has_render("model-1", "same-fp"));
        assert!(!cache.has_render("model-2", "same-fp"));
    }

    fn solid_swatch_sized(rgba: [u8; 4], edge: u32) -> Image {
        let mut bytes = Vec::with_capacity((edge * edge * 4) as usize);
        for _ in 0..(edge * edge) {
            bytes.extend_from_slice(&rgba);
        }
        let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(&bytes, edge, edge);
        Image::from_rgba8(buffer)
    }
}
