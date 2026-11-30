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
    crate::initialize_editor_registry();
    let project = unique_temp_dir();
    let dir = project.join("assets").join("textures");
    std::fs::create_dir_all(&dir).unwrap();
    let mut img = image::RgbaImage::new(200, 100);
    for pixel in img.pixels_mut() {
        *pixel = image::Rgba([255, 0, 0, 255]);
    }
    img.save(dir.join("red.png")).unwrap();

    let cache = ThumbnailCache::new(std::convert::identity);
    let asset = AssetEntry::new(
        "id1",
        "red.png",
        "acacia.image.texture",
        "assets/textures/red.png",
    )
    .with_import_action_sha256("fp1");
    let thumb = cache.thumbnail_for(&asset, project.to_str().unwrap());
    // Aspect-preserving fit within 64x64: width clamps to 64, height to 32.
    assert!(thumb.width() > 0 && thumb.width() <= THUMB_SIZE);
    assert!(thumb.height() > 0 && thumb.height() <= THUMB_SIZE);
    std::fs::remove_file(dir.join("red.png")).unwrap();
    // The source is gone, so only the cached decode can return the same pixels.
    let again = cache.thumbnail_for(&asset, project.to_str().unwrap());
    assert_eq!(again, thumb);

    std::fs::remove_dir_all(&project).ok();
}

#[test]
fn missing_image_source_falls_back_to_placeholder() {
    crate::initialize_editor_registry();
    let cache = ThumbnailCache::new(std::convert::identity);
    let asset = AssetEntry::new(
        "id2",
        "gone.png",
        "acacia.image.texture",
        "textures/gone.png",
    );
    let thumb = cache.thumbnail_for(&asset, "/nonexistent/project");
    assert_eq!(thumb.width(), THUMB_SIZE);
    assert_eq!(thumb.height(), THUMB_SIZE);
}

#[test]
fn placeholder_is_square_for_any_kind() {
    crate::initialize_editor_registry();
    let cache = ThumbnailCache::new(std::convert::identity);
    for kind in [
        "acacia.mesh.mesh",
        "Audio",
        "acacia.asset.script",
        "Totally Unknown",
    ] {
        let asset = AssetEntry::new("id", "x", kind, "x.bin");
        let thumb = cache.thumbnail_for(&asset, "/unused");
        assert_eq!(thumb.width(), THUMB_SIZE);
        assert_eq!(thumb.height(), THUMB_SIZE);
    }
}

/// A package decoder standing in for one this crate does not link: it claims
/// its own kind and decodes any file it finds into a wide stripe.
const STRIPES: acacia_editor::package::ThumbnailDecoder =
    acacia_editor::package::ThumbnailDecoder {
        package: "acacia-thumbnail-test",
        claims: |kind, _path| kind == "acacia.test.stripe",
        decode: |source| {
            source
                .is_file()
                .then(|| RgbaImage::from_pixel(128, 64, image::Rgba([90, 60, 30, 255])))
        },
    };

#[test]
fn a_package_decoder_previews_the_assets_it_claims() {
    crate::initialize_editor_registry();
    let project = unique_temp_dir();
    let dir = project.join("assets").join("stripes");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("wide.stripe"), b"stripe").unwrap();

    let cache = ThumbnailCache::new(std::convert::identity);
    let asset = AssetEntry::new(
        "stripe1",
        "wide.stripe",
        "acacia.test.stripe",
        "assets/stripes/wide.stripe",
    )
    .with_import_action_sha256("fp1");
    assert!(cache.has_thumbnail(&asset));
    let thumb = cache.thumbnail_for(&asset, project.to_str().unwrap());
    // 128x64 fit within 64x64 -> 64x32: the decoder's image, not the swatch.
    assert_eq!(
        (thumb.width(), thumb.height()),
        (THUMB_SIZE, THUMB_SIZE / 2)
    );
    std::fs::remove_file(dir.join("wide.stripe")).unwrap();
    // The source is gone, so only the cached decode can return the same pixels.
    let again = cache.thumbnail_for(&asset, project.to_str().unwrap());
    assert_eq!(again, thumb);

    let unclaimed = AssetEntry::new("other", "wide.bin", "acacia.test.other", "assets/wide.bin");
    assert!(!cache.has_thumbnail(&unclaimed));

    std::fs::remove_dir_all(&project).ok();
}

#[test]
fn a_claimed_asset_without_its_source_falls_back_to_placeholder() {
    crate::initialize_editor_registry();
    let cache = ThumbnailCache::new(std::convert::identity);
    let asset = AssetEntry::new(
        "stripe2",
        "gone.stripe",
        "acacia.test.stripe",
        "stripes/gone.stripe",
    );
    let thumb = cache.thumbnail_for(&asset, "/nonexistent/project");
    assert_eq!(thumb.width(), THUMB_SIZE);
    assert_eq!(thumb.height(), THUMB_SIZE);
}

#[test]
fn cached_render_wins_over_a_model_placeholder() {
    crate::initialize_editor_registry();
    let cache = ThumbnailCache::new(std::convert::identity);
    let asset = AssetEntry::new("model-1", "hero", "acacia.asset.model", "assets/hero.fbx")
        .with_import_action_sha256("fp1");

    // No render yet: a Model row falls back to the per-kind placeholder swatch.
    assert!(!cache.has_render(&asset.id, &asset.import_action_sha256));
    let placeholder = cache.thumbnail_for(&asset, "/unused");
    assert_eq!(placeholder.width(), THUMB_SIZE);

    // Once a render is inserted, `thumbnail_for` returns it (a distinct 96x96
    // image here) instead of the 64x64 swatch.
    let render = solid_swatch_sized([10, 20, 30, 255], 96);
    cache.insert_render(&asset.id, &asset.import_action_sha256, render);
    assert!(cache.has_render(&asset.id, &asset.import_action_sha256));
    let shown = cache.thumbnail_for(&asset, "/unused");
    assert_eq!(shown.width(), 96);
    assert_eq!(shown.height(), 96);
}

#[test]
fn a_reimport_action_sha256_change_misses_the_stale_render() {
    crate::initialize_editor_registry();
    let cache = ThumbnailCache::new(std::convert::identity);
    cache.insert_render("model-1", "fp1", solid_swatch_sized([1, 2, 3, 255], 96));

    // The row now carries a new action digest (a reimport): the old render is a
    // miss, so the browser shows the placeholder until the new render lands.
    let reimported = AssetEntry::new("model-1", "hero", "acacia.asset.model", "assets/hero.fbx")
        .with_import_action_sha256("fp2");
    assert!(!cache.has_render(&reimported.id, &reimported.import_action_sha256));
    let shown = cache.thumbnail_for(&reimported, "/unused");
    assert_eq!(shown.width(), THUMB_SIZE);
}

#[test]
fn retain_renders_evicts_keys_outside_the_live_set() {
    let cache = ThumbnailCache::new(std::convert::identity);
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
    let cache = ThumbnailCache::new(std::convert::identity);
    cache.insert_render("model-1", "same-fp", solid_swatch_sized([0, 0, 0, 255], 96));
    cache.insert_render("model-2", "same-fp", solid_swatch_sized([0, 0, 0, 255], 96));

    cache.clear_renders();

    assert!(!cache.has_render("model-1", "same-fp"));
    assert!(!cache.has_render("model-2", "same-fp"));
}

fn solid_swatch_sized(rgba: [u8; 4], edge: u32) -> RgbaImage {
    RgbaImage::from_pixel(edge, edge, image::Rgba(rgba))
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(STRIPES);
}
