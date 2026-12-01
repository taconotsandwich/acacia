use super::*;

#[test]
fn auto_detects_array_variant() {
    let json = r#"
{
  "frames": [
{
  "filename": "a.png",
  "frame": {"x": 0, "y": 0, "w": 16, "h": 16},
  "trimmed": false,
  "spriteSourceSize": {"x": 0, "y": 0, "w": 16, "h": 16},
  "pivot": {"x": 0.5, "y": 0.5}
},
{
  "filename": "b.png",
  "frame": {"x": 16, "y": 0, "w": 16, "h": 16}
}
  ]
}
"#;
    let parsed = parse_metadata(json, SheetFormat::Auto).expect("parse");
    assert_eq!(parsed.frames.len(), 2);
    assert_eq!(parsed.frames[0].filename, "a.png");
    assert_eq!(parsed.frames[0].frame.w, 16);
    assert_eq!(parsed.frames[1].frame.x, 16);
}

#[test]
fn auto_detects_hash_variant() {
    let json = r#"
{
  "frames": {
"a.png": {"frame": {"x": 0, "y": 0, "w": 16, "h": 16}},
"b.png": {"frame": {"x": 16, "y": 0, "w": 16, "h": 16}}
  }
}
"#;
    let parsed = parse_metadata(json, SheetFormat::Auto).expect("parse");
    assert_eq!(parsed.frames.len(), 2);
    // BTreeMap orders alphabetically, so a.png comes first.
    assert_eq!(parsed.frames[0].filename, "a.png");
    assert_eq!(parsed.frames[1].filename, "b.png");
}

#[test]
fn sanitize_basis_strips_extension_and_paths() {
    assert_eq!(sanitize_basis("char/idle_0.png"), "char_idle_0");
    assert_eq!(sanitize_basis("idle.png"), "idle");
    assert_eq!(sanitize_basis("no_extension"), "no_extension");
    assert_eq!(sanitize_basis("nested\\path.png"), "nested_path");
}

#[test]
fn non_block_aligned_sheet_falls_back_to_rgba8_under_bc7() {
    use image::ImageEncoder;

    let id = acacia_core::AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-sheet-test-{id}"));
    let cache = std::env::temp_dir().join(format!("acacia-sheet-cache-{id}"));
    fs::create_dir_all(&dir).expect("create dir");
    let pixels: Vec<u8> = (0..5 * 3).flat_map(|_| [200u8, 120, 40, 255]).collect();
    let mut png = Vec::new();
    image::codecs::png::PngEncoder::new(&mut png)
        .write_image(&pixels, 5, 3, image::ExtendedColorType::Rgba8)
        .expect("encode png");
    fs::write(dir.join("odd.png"), &png).expect("write png");
    fs::write(
        dir.join("odd.json"),
        r#"{"frames":[{"filename":"f.png","frame":{"x":0,"y":0,"w":5,"h":3}}]}"#,
    )
    .expect("write json");
    let sheet_path = dir.join("odd.spritesheet");
    fs::write(&sheet_path, "[sheet]\nimage = \"odd.png\"\nmetadata = \"odd.json\"\n").expect("write sheet");

    let ctx = acacia_import_test_support::requests::execute_request_for(
        id,
        sheet_path.to_string_lossy().to_string(),
        cache.to_string_lossy().to_string(),
        dir.to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
        acacia_asset::ImportTarget::standard("macos", acacia_asset::ImportRole::Client).unwrap(),
    );

    let result = SpriteSheetImporter
        .execute(&ctx, &mut ())
        .expect("non-4x4 sheet must fall back cleanly to RGBA8");
    let bytes = fs::read(&result.outputs[0].output_path).expect("read ATEX bytes");
    assert_eq!(&bytes[..4], acacia_import_support::compression::ATEX_MAGIC);
    assert_eq!(
        u32::from_le_bytes(bytes[16..20].try_into().unwrap()),
        acacia_import_support::compression::FORMAT_RGBA8
    );
    assert_eq!(u32::from_le_bytes(bytes[20..24].try_into().unwrap()), 1);

    fs::remove_dir_all(&dir).ok();
    fs::remove_dir_all(&cache).ok();
}
