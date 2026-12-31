use std::collections::BTreeMap;

use super::*;
use acacia_asset::ImportTarget;
use acacia_core::AssetId;
use image::ImageEncoder;

fn make_temp_dir() -> PathBuf {
    let id = AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-atlas-test-{}", id));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

fn write_solid_png(path: &Path, w: u32, h: u32, color: [u8; 4]) {
    let pixels: Vec<u8> = (0..w * h).flat_map(|_| color).collect();
    let mut buf = Vec::new();
    image::codecs::png::PngEncoder::new(&mut buf)
        .write_image(&pixels, w, h, image::ExtendedColorType::Rgba8)
        .expect("encode png");
    fs::write(path, &buf).expect("write png");
}

#[test]
fn strict_import_input_paths_reject_atlas_absolute_and_parent_paths() {
    let asset_root = make_temp_dir();
    for pattern in ["/outside/*.png", "../outside/*.png"] {
        let source = AtlasSource {
            path: pattern.to_owned(),
            ..AtlasSource::default()
        };
        let error = resolve_sources(&asset_root, &[source]).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("must be a normalized asset-root-relative pattern")
        );
    }
    fs::remove_dir_all(asset_root).ok();
}

#[test]
fn strict_import_input_paths_do_not_fall_back_to_atlas_descriptor_directory() {
    let asset_root = make_temp_dir();
    let descriptor_images = asset_root.join("descriptors/images");
    fs::create_dir_all(&descriptor_images).expect("descriptor image dir");
    write_solid_png(&descriptor_images.join("button.png"), 1, 1, [255, 255, 255, 255]);
    let source = AtlasSource {
        path: "images/*.png".to_owned(),
        ..AtlasSource::default()
    };

    assert!(resolve_sources(&asset_root, &[source]).is_err());
    fs::remove_dir_all(asset_root).ok();
}

#[test]
fn unsupported_atlas_options_are_rejected_instead_of_ignored() {
    let project_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    for option in ["name = \"buttons\"", "allow_rotation = true"] {
        let atlas_path = project_dir.join("buttons.spriteatlas");
        fs::write(&atlas_path, format!("[atlas]\n{option}\n")).expect("write atlas");
        let source_key = acacia_asset::AssetKey::project("assets/buttons.spriteatlas").unwrap();
        let asset_id = source_key.deterministic_id();
        let request = ImportAnalyzeRequest::new(
            asset_id,
            source_key.clone(),
            atlas_path.to_string_lossy(),
            project_dir.to_string_lossy(),
            acacia_asset::ImporterSettings::empty(),
            ImportTarget::default(),
            BTreeMap::from([(source_key, asset_id)]),
        )
        .unwrap();
        let execute_request = acacia_import_test_support::requests::execute_request_for(
            asset_id,
            atlas_path.to_string_lossy().to_string(),
            cache_dir.to_string_lossy().to_string(),
            project_dir.to_string_lossy().to_string(),
            acacia_asset::ImporterSettings::empty(),
            ImportTarget::default(),
        );
        let field = option.split_once(' ').expect("option has a field").0;
        for error in [
            SpriteAtlasImporter
                .analyze(&request)
                .expect_err("analysis must reject unsupported option"),
            SpriteAtlasImporter
                .execute(&execute_request, &mut ())
                .expect_err("execution must reject unsupported option"),
        ] {
            let message = error.to_string();
            assert!(message.contains("failed to parse sprite atlas"));
            assert!(message.contains(&format!("unknown field `{field}`")));
        }
    }
    fs::remove_dir_all(project_dir).ok();
    fs::remove_dir_all(cache_dir).ok();
}

fn read_stored_sprite(path: &str) -> acacia_render2d::sprite_asset::StoredSprite {
    let bytes = fs::read(path).expect("read sprite cache");
    acacia_binary::from_value(acacia_binary::binary_value::decode(&bytes).expect("decode sprite AVAL"))
        .expect("convert sprite value")
}

/// Import a one-source atlas whose `[atlas]` table carries `atlas_body`,
/// and report the `pixels_per_unit` baked into the emitted sprite.
fn atlas_sprite_pixels_per_unit(atlas_body: &str) -> Result<f32, AssetRegistryError> {
    let project_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let sources_dir = project_dir.join("ui");
    fs::create_dir_all(&sources_dir).expect("source dir");
    write_solid_png(&sources_dir.join("a.png"), 16, 16, [255, 0, 0, 255]);

    let atlas_path = project_dir.join("buttons.spriteatlas");
    fs::write(
        &atlas_path,
        format!("[atlas]\n{atlas_body}\n[[atlas.sources]]\npath = \"ui/*.png\"\n"),
    )
    .expect("write atlas");

    let ctx = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        atlas_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        project_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
        ImportTarget::default(),
    );

    let outcome = SpriteAtlasImporter.execute(&ctx, &mut ()).map(|result| {
        let sprite = result
            .outputs
            .iter()
            .find(|output| output.type_name == "acacia.render2d.sprite")
            .expect("atlas emits at least one sprite");
        read_stored_sprite(&sprite.output_path).pixels_per_unit
    });

    fs::remove_dir_all(&project_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
    outcome
}

#[test]
fn atlas_descriptor_sets_pixels_per_unit() {
    assert_eq!(
        atlas_sprite_pixels_per_unit("pixels_per_unit = 16.0\n").expect("an explicit pixels_per_unit must import"),
        16.0
    );
    assert_eq!(
        atlas_sprite_pixels_per_unit("").expect("an omitted pixels_per_unit must import"),
        100.0
    );
    for invalid in ["0.0", "-8.0", "nan", "inf"] {
        let error = atlas_sprite_pixels_per_unit(&format!("pixels_per_unit = {invalid}\n"))
            .expect_err("an invalid pixels_per_unit must be rejected");
        assert!(
            error
                .to_string()
                .contains("atlas.pixels_per_unit must be finite and greater than zero"),
            "unexpected error for pixels_per_unit = {invalid}: {error}"
        );
    }
}

#[test]
fn pack_four_pngs_fits_and_no_overlap() {
    let project_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let sources_dir = project_dir.join("ui");
    fs::create_dir_all(&sources_dir).expect("source dir");
    write_solid_png(&sources_dir.join("a.png"), 16, 16, [255, 0, 0, 255]);
    write_solid_png(&sources_dir.join("b.png"), 16, 16, [0, 255, 0, 255]);
    write_solid_png(&sources_dir.join("c.png"), 16, 16, [0, 0, 255, 255]);
    write_solid_png(&sources_dir.join("d.png"), 16, 16, [255, 255, 0, 255]);

    let atlas_path = project_dir.join("buttons.spriteatlas");
    fs::write(
        &atlas_path,
        r#"
[atlas]
max_size = 256
padding = 0
trim = false

[[atlas.sources]]
path = "ui/*.png"
"#,
    )
    .expect("write atlas");

    let asset_id = AssetId::new();
    let ctx = acacia_import_test_support::requests::execute_request_for(
        asset_id,
        atlas_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        project_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
        ImportTarget::default(),
    );

    let result = SpriteAtlasImporter
        .execute(&ctx, &mut ())
        .expect("atlas import should succeed");

    // 1 image + 4 sprites + 1 atlas = 6 outputs.
    assert_eq!(
        result.outputs.len(),
        6,
        "expected 6 outputs got {}",
        result.outputs.len()
    );

    // Atlas cache — find the entry.
    let atlas_output = result
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("atlas.acaciadata"))
        .expect("atlas output");
    let atlas_bytes = fs::read(&atlas_output.output_path).expect("read atlas cache");
    let stored: acacia_render2d::sprite_asset::StoredTextureAtlas =
        acacia_binary::from_value(acacia_binary::binary_value::decode(&atlas_bytes).expect("decode atlas AVAL"))
            .expect("convert atlas value");
    assert_eq!(stored.sprites.len(), 4);
    // No two sprites overlap.
    for (i, a) in stored.sprites.iter().enumerate() {
        for b in stored.sprites.iter().skip(i + 1) {
            assert!(
                !a.rect.intersects_open(b.rect),
                "atlas sprite rects overlap: {:?} vs {:?}",
                a.rect,
                b.rect
            );
        }
    }

    fs::remove_dir_all(&project_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn non_block_aligned_atlas_falls_back_to_rgba8_under_bc7() {
    let project_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let sources_dir = project_dir.join("ui");
    fs::create_dir_all(&sources_dir).expect("source dir");
    write_solid_png(&sources_dir.join("odd.png"), 2, 2, [200, 100, 50, 255]);

    let atlas_path = project_dir.join("odd.spriteatlas");
    fs::write(
        &atlas_path,
        "[atlas]\npadding = 0\ntrim = false\ncompression = \"bc7\"\n[[atlas.sources]]\npath = \"ui/*.png\"\n",
    )
    .expect("write atlas");

    let ctx = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        atlas_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        project_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
        ImportTarget::default(),
    );

    let result = SpriteAtlasImporter
        .execute(&ctx, &mut ())
        .expect("non-4x4 atlas must fall back to RGBA8 instead of failing BC7 compression");
    let bytes = fs::read(&result.outputs[0].output_path).expect("read ATEX bytes");
    assert_eq!(&bytes[..4], acacia_import_support::compression::ATEX_MAGIC);
    let format = u32::from_le_bytes(bytes[16..20].try_into().unwrap());
    let mip_count = u32::from_le_bytes(bytes[20..24].try_into().unwrap());
    assert_eq!(format, acacia_import_support::compression::FORMAT_RGBA8);
    assert_eq!(mip_count, 1);

    fs::remove_dir_all(&project_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}

#[test]
fn linear_premultiplied_atlas_avoids_srgb_premultiply_distortion() {
    let project_dir = make_temp_dir();
    let cache_dir = make_temp_dir();
    let sources_dir = project_dir.join("ui");
    fs::create_dir_all(&sources_dir).expect("source dir");
    write_solid_png(&sources_dir.join("linear.png"), 4, 4, [200, 100, 0, 128]);

    let atlas_path = project_dir.join("linear.spriteatlas");
    fs::write(
        &atlas_path,
        concat!(
            "[atlas]\npadding = 0\ntrim = false\ncompression = \"none\"\n",
            "color_space = \"linear\"\npremultiply = true\n",
            "[[atlas.sources]]\npath = \"ui/*.png\"\n",
        ),
    )
    .expect("write atlas");

    let ctx = acacia_import_test_support::requests::execute_request_for(
        AssetId::new(),
        atlas_path.to_string_lossy().to_string(),
        cache_dir.to_string_lossy().to_string(),
        project_dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
        ImportTarget::default(),
    );

    let result = SpriteAtlasImporter.execute(&ctx, &mut ()).expect("import linear atlas");
    let bytes = fs::read(&result.outputs[0].output_path).expect("read ATEX bytes");
    assert_eq!(
        u32::from_le_bytes(bytes[16..20].try_into().unwrap()),
        acacia_import_support::compression::FORMAT_RGBA8
    );
    let pixel = &bytes[28..32];
    assert!(
        (pixel[0] as i16 - 100).abs() <= 1 && (pixel[1] as i16 - 50).abs() <= 1 && pixel[3] == 128,
        "expected linear premultiplied RGBA ~[100, 50, 0, 128], got {pixel:?}",
    );

    fs::remove_dir_all(&project_dir).ok();
    fs::remove_dir_all(&cache_dir).ok();
}
