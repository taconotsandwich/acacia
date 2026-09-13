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
#[cfg(feature = "editor-package-acacia-video")]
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
    let reimported = AssetEntry::new("model-1", "hero", "acacia.asset.model", "assets/hero.fbx")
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
