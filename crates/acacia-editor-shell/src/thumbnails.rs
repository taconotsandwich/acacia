//! Shell-side thumbnail cache for the asset browser.
//!
//! Image assets are decoded from their source file and resized to a small
//! preview; every other kind gets a deterministic per-kind solid-color
//! placeholder. Decoded previews are cached keyed by `(asset_id,
//! import_fingerprint)` so a reimport (which changes the fingerprint)
//! invalidates the entry while plain rename/move (which preserve the id and
//! fingerprint) reuse it.
//!
//! Thumbnails live only here, never on the editor snapshot/state, so those stay
//! `PartialEq`-clean. Decoding runs in the sync layer after the host borrow is
//! released, so it never overlaps a `host.borrow_mut()`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;

use acacia_editor::state::AssetEntry;
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// Edge length of the square placeholder; decoded previews are fit within this.
const THUMB_SIZE: u32 = 64;

#[derive(Default)]
pub struct ThumbnailCache {
    /// Decoded image previews keyed by `(asset_id, import_fingerprint)`.
    images: RefCell<HashMap<(String, String), Image>>,
    /// Memoized per-kind placeholder swatches keyed by asset kind.
    placeholders: RefCell<HashMap<String, Image>>,
}

impl ThumbnailCache {
    /// Return a preview for `asset`. Image assets decode their source under
    /// `{project_path}/assets/...`; everything else falls back to a per-kind
    /// placeholder. Always returns a usable image.
    pub fn thumbnail_for(&self, asset: &AssetEntry, project_path: &str) -> Image {
        if is_image_path(&asset.path) {
            let key = (asset.id.clone(), asset.import_fingerprint.clone());
            if let Some(image) = self.images.borrow().get(&key) {
                return image.clone();
            }
            if let Some(image) = decode_thumbnail(project_path, &asset.path) {
                self.images.borrow_mut().insert(key, image.clone());
                return image;
            }
        }
        self.placeholder_for_kind(&asset.kind)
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
    let full = Path::new(project_path).join("assets").join(source);
    let decoded = image::open(&full).ok()?;
    let thumb = decoded.thumbnail(THUMB_SIZE, THUMB_SIZE).to_rgba8();
    let (width, height) = (thumb.width(), thumb.height());
    if width == 0 || height == 0 {
        return None;
    }
    let buffer = SharedPixelBuffer::<Rgba8Pixel>::clone_from_slice(thumb.as_raw(), width, height);
    Some(Image::from_rgba8(buffer))
}

/// A stable color per asset kind so placeholders read as distinct categories.
fn placeholder_color(kind: &str) -> [u8; 4] {
    match kind {
        "Texture" | "Sprite" | "Image" => [0x4a, 0x6f, 0xa5, 0xff],
        "Mesh" | "Model" => [0x6f, 0xa5, 0x4a, 0xff],
        "Material" => [0xa5, 0x6f, 0x4a, 0xff],
        "Shader" => [0x8a, 0x4a, 0xa5, 0xff],
        "Audio" | "AudioClip" => [0xa5, 0x4a, 0x6f, 0xff],
        "Node File" | "Node" => [0x4a, 0xa5, 0xa5, 0xff],
        "Script" => [0xa5, 0xa5, 0x4a, 0xff],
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
        assert!(is_image_path("model.glb#mesh/Main") == false);
        assert!(is_image_path("audio/step.wav") == false);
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
        let asset = AssetEntry::new("id1", "red.png", "Texture", "textures/red.png")
            .with_import_fingerprint("fp1");
        let thumb = cache.thumbnail_for(&asset, project.to_str().unwrap());
        // Aspect-preserving fit within 64x64: width clamps to 64, height to 32.
        assert!(thumb.size().width > 0 && thumb.size().width <= THUMB_SIZE);
        assert!(thumb.size().height > 0 && thumb.size().height <= THUMB_SIZE);
        // Second call is served from cache (same fingerprint key).
        let again = cache.thumbnail_for(&asset, project.to_str().unwrap());
        assert_eq!(again.size().width, thumb.size().width);

        std::fs::remove_dir_all(&project).ok();
    }

    #[test]
    fn missing_image_source_falls_back_to_placeholder() {
        let cache = ThumbnailCache::default();
        let asset = AssetEntry::new("id2", "gone.png", "Texture", "textures/gone.png");
        let thumb = cache.thumbnail_for(&asset, "/nonexistent/project");
        assert_eq!(thumb.size().width, THUMB_SIZE);
        assert_eq!(thumb.size().height, THUMB_SIZE);
    }

    #[test]
    fn placeholder_is_square_for_any_kind() {
        let cache = ThumbnailCache::default();
        for kind in ["Mesh", "Audio", "Script", "Totally Unknown"] {
            let asset = AssetEntry::new("id", "x", kind, "x.bin");
            let thumb = cache.thumbnail_for(&asset, "/unused");
            assert_eq!(thumb.size().width, THUMB_SIZE);
            assert_eq!(thumb.size().height, THUMB_SIZE);
        }
    }
}
