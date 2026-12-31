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
    let asset = AssetEntry::new("id1", "red.png", "acacia.image.texture", "assets/textures/red.png")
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
    let asset = AssetEntry::new("id2", "gone.png", "acacia.image.texture", "textures/gone.png");
    let thumb = cache.thumbnail_for(&asset, "/nonexistent/project");
    assert_eq!(thumb.width(), THUMB_SIZE);
    assert_eq!(thumb.height(), THUMB_SIZE);
}

#[test]
fn placeholder_is_square_for_any_kind() {
    crate::initialize_editor_registry();
    let cache = ThumbnailCache::new(std::convert::identity);
    for kind in ["acacia.mesh.mesh", "Audio", "acacia.asset.script", "Totally Unknown"] {
        let asset = AssetEntry::new("id", "x", kind, "x.bin");
        let thumb = cache.thumbnail_for(&asset, "/unused");
        assert_eq!(thumb.width(), THUMB_SIZE);
        assert_eq!(thumb.height(), THUMB_SIZE);
    }
}

/// A package decoder standing in for one this crate does not link: it claims
/// its own kind and decodes any file it finds into a wide stripe.
const STRIPES: acacia_editor::package::ThumbnailDecoder = acacia_editor::package::ThumbnailDecoder {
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
    assert_eq!((thumb.width(), thumb.height()), (THUMB_SIZE, THUMB_SIZE / 2));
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
    let asset = AssetEntry::new("stripe2", "gone.stripe", "acacia.test.stripe", "stripes/gone.stripe");
    let thumb = cache.thumbnail_for(&asset, "/nonexistent/project");
    assert_eq!(thumb.width(), THUMB_SIZE);
    assert_eq!(thumb.height(), THUMB_SIZE);
}

#[test]
fn cached_render_wins_over_a_model_placeholder() {
    crate::initialize_editor_registry();
    let cache = ThumbnailCache::new(std::convert::identity);
    let asset =
        AssetEntry::new("model-1", "hero", "acacia.asset.model", "assets/hero.fbx").with_import_action_sha256("fp1");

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
    let reimported =
        AssetEntry::new("model-1", "hero", "acacia.asset.model", "assets/hero.fbx").with_import_action_sha256("fp2");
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

/// A render of 8 by 8 pixels takes 256 bytes, so the cache holds two.
#[test]
fn a_dropped_render_is_drawn_again_only_once_it_is_asked_for() {
    let cache = ThumbnailCache::with_render_limit(std::convert::identity, 512);
    for model in ["first", "second", "third"] {
        cache.insert_render(model, "fp", solid_swatch_sized([0, 0, 0, 255], 8));
    }
    assert!(cache.take_renders_asked_again().is_empty());

    assert!(!cache.has_render("first", "fp"));
    let first: HashSet<ThumbnailKey> = [("first".to_string(), "fp".to_string())].into();
    assert_eq!(cache.take_renders_asked_again(), first);
    assert!(cache.take_renders_asked_again().is_empty());
    assert!(cache.has_render("second", "fp") && cache.has_render("third", "fp"));

    // A model the cache never held is not one it dropped.
    assert!(!cache.has_render("unknown", "fp"));
    assert!(cache.take_renders_asked_again().is_empty());
}

#[test]
fn a_dropped_render_of_a_deleted_model_is_not_asked_for_again() {
    let cache = ThumbnailCache::with_render_limit(std::convert::identity, 256);
    cache.insert_render("deleted", "fp", solid_swatch_sized([0, 0, 0, 255], 8));
    cache.insert_render("kept", "fp", solid_swatch_sized([0, 0, 0, 255], 8));

    cache.retain_renders(&[("kept".to_string(), "fp".to_string())].into());

    assert!(!cache.has_render("deleted", "fp"));
    assert!(cache.take_renders_asked_again().is_empty());
}

fn solid_swatch_sized(rgba: [u8; 4], edge: u32) -> RgbaImage {
    RgbaImage::from_pixel(edge, edge, image::Rgba(rgba))
}

fn import_field(key: &str, value: &str) -> acacia_editor::state::InspectorField {
    let mut field = acacia_editor::state::InspectorField::new("Import", key, value);
    field.field_key = key.to_string();
    field.editable = true;
    field
}

#[test]
fn sprite_asset_preview_paints_nine_slice_borders_and_pivot_using_raw_cache() {
    crate::initialize_editor_registry();
    let project = unique_temp_dir();
    let dir = project.join("assets").join("sprites");
    std::fs::create_dir_all(&dir).unwrap();
    let img = RgbaImage::from_pixel(64, 48, image::Rgba([16, 20, 24, 255]));
    img.save(dir.join("panel.png")).unwrap();

    let dims = crate::sprite_preview::image_preview_dimensions(project.to_str().unwrap(), "assets/sprites/panel.png");
    assert_eq!(dims, Some((64, 48)));

    let cache = ThumbnailCache::new(std::convert::identity);
    let mut asset = AssetEntry::new(
        "sprite-1",
        "panel.png",
        "acacia.render2d.sprite",
        "assets/sprites/panel.png",
    )
    .with_import_action_sha256("fp1");
    asset.inspector_fields = vec![
        import_field("/asset_kind", "sprite"),
        import_field("/sprite/border", "[10.0, 6.0, 12.0, 8.0]"),
        import_field("/sprite/pivot", "[0.5, 0.25]"),
    ];

    let preview = cache.image_preview_for(&asset, project.to_str().unwrap()).unwrap();
    assert_eq!(preview.dimensions(), (64, 48));
    // Border lines painted at x=10, x=64-12=52, y=8, y=48-6=42; interior stays raw.
    assert_eq!(*preview.get_pixel(2, 2), image::Rgba([16, 20, 24, 255]));
    assert_ne!(*preview.get_pixel(10, 20), image::Rgba([16, 20, 24, 255]));
    assert_ne!(*preview.get_pixel(52, 20), image::Rgba([16, 20, 24, 255]));
    assert_ne!(*preview.get_pixel(25, 8), image::Rgba([16, 20, 24, 255]));
    assert_ne!(*preview.get_pixel(25, 42), image::Rgba([16, 20, 24, 255]));
    // Pivot crosshair at (0.5 * 64, (1.0 - 0.25) * 48) = (32, 36).
    assert_eq!(
        *preview.get_pixel(32, 36),
        image::Rgba(acacia_editor_theme::viewport::rgba_u8(acacia_editor_theme::ACCENT))
    );

    // Removing the source file proves changing borders reuses last_raw_preview without re-decoding
    // and replaces sprite-1's older preview signature instead of retaining both.
    std::fs::remove_file(dir.join("panel.png")).unwrap();
    asset.inspector_fields = vec![
        import_field("/asset_kind", "sprite"),
        import_field("/sprite/border", "[4.0, 4.0, 4.0, 4.0]"),
        import_field("/sprite/pivot", "[0.25, 0.75]"),
    ];
    let updated = cache.image_preview_for(&asset, project.to_str().unwrap()).unwrap();
    assert_eq!(
        cache.previews.borrow().len(),
        1,
        "updating a sprite's guide signature must drop its older cached preview"
    );
    assert_eq!(
        *updated.get_pixel(10, 20),
        image::Rgba([16, 20, 24, 255]),
        "old border line must not linger on the raw cached image"
    );
    assert_ne!(*updated.get_pixel(4, 20), image::Rgba([16, 20, 24, 255]));
    assert_eq!(
        *updated.get_pixel(16, 12),
        image::Rgba(acacia_editor_theme::viewport::rgba_u8(acacia_editor_theme::ACCENT))
    );

    // Non-sprite texture with the same asset id replaces the sprite-guided preview in place.
    let mut texture = AssetEntry::new(
        "sprite-1",
        "panel.png",
        "acacia.image.texture",
        "assets/sprites/panel.png",
    )
    .with_import_action_sha256("fp1");
    texture.inspector_fields = vec![import_field("/asset_kind", "texture")];
    let raw_tex = cache.image_preview_for(&texture, project.to_str().unwrap()).unwrap();
    assert_eq!(cache.previews.borrow().len(), 1);
    assert_eq!(*raw_tex.get_pixel(4, 20), image::Rgba([16, 20, 24, 255]));
    assert_eq!(*raw_tex.get_pixel(16, 12), image::Rgba([16, 20, 24, 255]));

    // Previewing a second asset replaces last_raw_preview so only the asset shown last stays kept.
    let second_img = RgbaImage::from_pixel(32, 32, image::Rgba([40, 50, 60, 255]));
    second_img.save(dir.join("second.png")).unwrap();
    let second_asset = AssetEntry::new(
        "sprite-2",
        "second.png",
        "acacia.render2d.sprite",
        "assets/sprites/second.png",
    )
    .with_import_action_sha256("fp2");
    let _ = cache
        .image_preview_for(&second_asset, project.to_str().unwrap())
        .unwrap();
    assert_eq!(
        cache
            .last_raw_preview
            .borrow()
            .as_ref()
            .map(|raw| raw.asset_id.as_str()),
        Some("sprite-2"),
        "only the asset shown last keeps a raw decoded copy"
    );

    std::fs::remove_dir_all(&project).ok();
}

#[test]
fn paint_sprite_preview_guides_scales_borders_onto_shrunk_preview_canvas() {
    let bg = image::Rgba([16, 20, 24, 255]);
    // 8000x4000 source shrunk 40x onto a 200x100 preview canvas (scale = 0.025).
    let mut canvas = RgbaImage::from_pixel(200, 100, bg);
    let guides = crate::sprite_preview::SpritePreviewGuides {
        border: [800.0, 400.0, 1200.0, 600.0],
        pivot: [0.25, 0.5],
    };
    crate::sprite_preview::paint_sprite_preview_guides(&mut canvas, (8000, 4000), guides);

    // Scaled lines: left = 800 * 0.025 = 20, right = 200 - 1200 * 0.025 = 170,
    // top = 600 * 0.025 = 15, bottom = 100 - 400 * 0.025 = 90.
    assert_ne!(*canvas.get_pixel(20, 40), bg, "scaled left border at x=20");
    assert_ne!(*canvas.get_pixel(170, 40), bg, "scaled right border at x=170");
    assert_ne!(*canvas.get_pixel(100, 15), bg, "scaled top border at y=15");
    assert_ne!(*canvas.get_pixel(100, 90), bg, "scaled bottom border at y=90");
    assert_eq!(*canvas.get_pixel(199, 40), bg, "unscaled border must not clamp to edge");
    assert_eq!(
        *canvas.get_pixel(0, 40),
        bg,
        "unscaled right border must not clamp to 0"
    );
    assert_eq!(
        *canvas.get_pixel(50, 50),
        image::Rgba(acacia_editor_theme::viewport::rgba_u8(acacia_editor_theme::ACCENT)),
        "pivot crosshair lands at (0.25 * 200, 0.5 * 100) = (50, 50)"
    );
}

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(STRIPES);
}
