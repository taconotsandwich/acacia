use std::collections::BTreeMap;

use acacia_animation2d::skeleton::{Skeleton2D, Skin2D, decode_skeleton_2d, decode_skin_2d};
use acacia_animation2d::tracks::{AnimationClip2D, decode_animation_clip_2d};
use acacia_asset::{AssetKey, ImportAnalyzeRequest, ImportTarget, Importer, ImporterSettings};
use acacia_core::{AssetId, Rect, Vector2};
use image::{ImageBuffer, Rgba};

use super::*;

fn write_test_png(path: &Path, width: u32, height: u32) {
    let img: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_pixel(width, height, Rgba([200, 120, 80, 255]));
    img.save(path).expect("write PNG fixture");
}

#[test]
fn end_to_end_spine_json_import_emits_decodable_assets() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();

    let png_path = root.join("hero.png");
    write_test_png(&png_path, 16, 16);

    let atlas_path = root.join("hero.atlas");
    std::fs::write(
        &atlas_path,
        concat!(
            "hero.png\nsize: 16, 16\nfilter: Linear, Linear\nrepeat: none\n",
            "body\n  bounds: 0, 0, 8, 8\nshield\n  bounds: 8, 0, 8, 8\n",
        ),
    )
    .unwrap();

    let source_path = root.join("hero.spine-json");
    std::fs::write(
        &source_path,
        r#"{
          "skeleton": { "spine": "4.2.33" },
          "bones": [{ "name": "root" }, { "name": "torso", "parent": "root", "length": 10 }],
          "slots": [{ "name": "main", "bone": "torso", "attachment": "body" }],
          "skins": [
            {
              "name": "default",
              "attachments": {
                "main": { "body": { "type": "region", "path": "body", "width": 8, "height": 8 } }
              }
            },
            {
              "name": "armored",
              "attachments": {
                "main": { "body": { "type": "region", "path": "shield", "width": 8, "height": 8 } }
              }
            }
          ],
          "animations": {
            "idle": {
              "bones": {
                "torso": { "rotate": [{ "time": 0.0, "value": 0.0 }, { "time": 0.5, "value": 45.0 }] }
              }
            }
          }
        }"#,
    )
    .unwrap();

    let asset_id = AssetId::new();
    let key = AssetKey::project("assets/hero.spine-json").unwrap();
    let analyze_req = ImportAnalyzeRequest::new(
        asset_id,
        key.clone(),
        source_path.to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([(key, asset_id)]),
    )
    .unwrap();

    let analysis = SpineImporter.analyze(&analyze_req).expect("analyze must succeed");
    assert!(analysis.source_inputs().contains(&atlas_path));
    assert!(analysis.source_inputs().contains(&png_path));

    let out_dir = root.join("cache");
    let exec_req = acacia_import_test_support::test_execute_request(&SpineImporter, &analyze_req, &analysis, &out_dir);
    let result = SpineImporter.execute(&exec_req, &mut ()).expect("execute must succeed");
    exec_req.validate_result(&result).expect("DAG result must validate");

    let skel_out = result
        .outputs
        .iter()
        .find(|o| o.type_name == Skeleton2D::TYPE_NAME)
        .expect("primary Skeleton2D output");
    assert_eq!(skel_out.asset_id, asset_id);
    let decoded_skel = decode_skeleton_2d(&std::fs::read(&skel_out.output_path).unwrap()).unwrap();
    assert_eq!(acacia_animation2d::engine::skeleton_name(&decoded_skel), "hero");
    assert!(acacia_animation2d::engine::skeleton_named_skin(&decoded_skel, "armored").is_some());
    assert!(acacia_animation2d::engine::skeleton_named_clip(&decoded_skel, "idle").is_some());

    let skin_out = result
        .outputs
        .iter()
        .find(|o| o.type_name == Skin2D::TYPE_NAME)
        .expect("Skin2D subasset output");
    let decoded_skin = decode_skin_2d(&std::fs::read(&skin_out.output_path).unwrap()).unwrap();
    assert_eq!(acacia_animation2d::engine::skin_name(&decoded_skin), "armored");
    assert_eq!(acacia_animation2d::engine::skin_skeleton_id(&decoded_skin), asset_id);

    let clip_out = result
        .outputs
        .iter()
        .find(|o| o.type_name == AnimationClip2D::TYPE_NAME)
        .expect("AnimationClip2D subasset output");
    let decoded_clip = decode_animation_clip_2d(&std::fs::read(&clip_out.output_path).unwrap()).unwrap();
    assert_eq!(acacia_animation2d::engine::clip_2d_name(&decoded_clip), "idle");
    assert_eq!(acacia_animation2d::engine::clip_2d_skeleton_id(&decoded_clip), asset_id);
}

#[test]
fn rejects_atlas_page_path_traversal() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::write(root.join("evil.atlas"), "../escape.png\nsize: 8, 8\n").unwrap();
    let source = root.join("evil.spine-json");
    std::fs::write(
        &source,
        r#"{ "skeleton": { "spine": "4.2.0" }, "bones": [{ "name": "root" }] }"#,
    )
    .unwrap();

    let asset_id = AssetId::new();
    let key = AssetKey::project("assets/evil.spine-json").unwrap();
    let analyze_req = ImportAnalyzeRequest::new(
        asset_id,
        key.clone(),
        source.to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([(key, asset_id)]),
    )
    .unwrap();
    let err = SpineImporter.analyze(&analyze_req).expect_err("traversal must fail");
    assert!(err.to_string().contains("relative path"), "{err}");
}

#[test]
fn rejects_colliding_subasset_fragments_for_regions_skins_and_clips() {
    let run_case = |atlas_body: &str, json_body: &str| -> String {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        write_test_png(&root.join("hero.png"), 16, 16);
        std::fs::write(root.join("hero.atlas"), atlas_body).unwrap();
        let source = root.join("hero.spine-json");
        std::fs::write(&source, json_body).unwrap();

        let asset_id = AssetId::new();
        let key = AssetKey::project("assets/hero.spine-json").unwrap();
        let analyze_req = ImportAnalyzeRequest::new(
            asset_id,
            key.clone(),
            source.to_string_lossy().into_owned(),
            root.to_string_lossy().into_owned(),
            ImporterSettings::empty(),
            ImportTarget::default(),
            BTreeMap::from([(key, asset_id)]),
        )
        .unwrap();
        let analysis = SpineImporter.analyze(&analyze_req).unwrap();
        let exec_req =
            acacia_import_test_support::test_execute_request(&SpineImporter, &analyze_req, &analysis, &root.join("c"));
        SpineImporter
            .execute(&exec_req, &mut ())
            .expect_err("sanitized fragment collision must return an error")
            .to_string()
    };

    let region_err = run_case(
        "hero.png\nsize: 16, 16\na/b\n  bounds: 0, 0, 8, 8\na_b\n  bounds: 8, 0, 8, 8\n",
        r#"{ "skeleton": { "spine": "4.2.0" }, "bones": [{ "name": "root" }] }"#,
    );
    assert!(region_err.contains("a/b") && region_err.contains("a_b"), "{region_err}");

    let skin_err = run_case(
        "hero.png\nsize: 16, 16\nbody\n  bounds: 0, 0, 8, 8\n",
        r#"{
          "skeleton": { "spine": "4.2.0" },
          "bones": [{ "name": "root" }],
          "skins": [{ "name": "a/b" }, { "name": "a_b" }]
        }"#,
    );
    assert!(skin_err.contains("a/b") && skin_err.contains("a_b"), "{skin_err}");

    let clip_err = run_case(
        "hero.png\nsize: 16, 16\nbody\n  bounds: 0, 0, 8, 8\n",
        r#"{
          "skeleton": { "spine": "4.2.0" },
          "bones": [{ "name": "root" }],
          "animations": { "a/b": {}, "a_b": {} }
        }"#,
    );
    assert!(clip_err.contains("a/b") && clip_err.contains("a_b"), "{clip_err}");
}

#[test]
fn downscales_sprite_rects_when_page_exceeds_target_max_texture_size() {
    use acacia_asset::{ImportRole, TextureFormatOverride};
    use acacia_render2d::sprite_asset::{StoredSprite, StoredTextureAtlas};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    write_test_png(&root.join("hero.png"), 64, 64);
    std::fs::write(
        root.join("hero.atlas"),
        concat!(
            "hero.png\nsize: 64, 64\n",
            "body\n  bounds: 0, 0, 32, 32\n",
            "shield\n  bounds: 32, 0, 32, 32\n  split: 4, 4, 4, 4\n",
        ),
    )
    .unwrap();
    let source = root.join("hero.spine-json");
    std::fs::write(
        &source,
        r#"{
          "skeleton": { "spine": "4.2.0" },
          "bones": [{ "name": "root" }],
          "slots": [{ "name": "s", "bone": "root", "attachment": "shield" }],
          "skins": [{
            "name": "default",
            "attachments": {
              "s": { "shield": { "type": "region", "path": "shield", "width": 32, "height": 32 } }
            }
          }]
        }"#,
    )
    .unwrap();

    let target = ImportTarget::new(
        "linux",
        "x86_64",
        ImportRole::Client,
        TextureFormatOverride::Original,
        16,
    )
    .unwrap();
    let asset_id = AssetId::new();
    let key = AssetKey::project("assets/hero.spine-json").unwrap();
    let analyze_req = ImportAnalyzeRequest::new(
        asset_id,
        key.clone(),
        source.to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        target,
        BTreeMap::from([(key, asset_id)]),
    )
    .unwrap();
    let analysis = SpineImporter.analyze(&analyze_req).unwrap();
    let exec_req =
        acacia_import_test_support::test_execute_request(&SpineImporter, &analyze_req, &analysis, &root.join("cache"));
    let result = SpineImporter.execute(&exec_req, &mut ()).unwrap();

    let atlas_out = result
        .outputs
        .iter()
        .find(|o| o.type_name == "acacia.render2d.textureatlas")
        .expect("texture atlas output");
    let atlas_val = acacia_binary::binary_value::decode(&std::fs::read(&atlas_out.output_path).unwrap()).unwrap();
    let stored_atlas: StoredTextureAtlas = acacia_binary::from_value(atlas_val).unwrap();
    assert_eq!((stored_atlas.width, stored_atlas.height), (16, 16));

    let shield_out = result
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("sprite/p0/shield.acaciadata"))
        .expect("shield sprite output");
    let shield_val = acacia_binary::binary_value::decode(&std::fs::read(&shield_out.output_path).unwrap()).unwrap();
    let stored_shield: StoredSprite = acacia_binary::from_value(shield_val).unwrap();
    assert_eq!(
        stored_shield.rect,
        Rect::from_min_max(Vector2::new(8.0, 0.0), Vector2::new(16.0, 8.0))
    );
    assert_eq!(stored_shield.border, Some([1.0, 1.0, 1.0, 1.0]));
    assert!((stored_shield.pixels_per_unit - 25.0).abs() < 1e-5);
}

#[test]
fn normalizes_heterogeneous_rotated_trimmed_sequence_frames_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    write_test_png(&root.join("fx.png"), 16, 16);
    std::fs::write(
        root.join("fx.atlas"),
        concat!(
            "fx.png\nsize: 16, 16\n",
            "spark1\n  bounds: 0, 0, 8, 8\n  offsets: 0, 0, 8, 8\n  rotate: 0\n",
            "spark2\n  bounds: 8, 0, 4, 8\n  offsets: 2, 0, 8, 8\n  rotate: 90\n",
        ),
    )
    .unwrap();
    let source = root.join("fx.spine-json");
    std::fs::write(
        &source,
        r#"{
          "skeleton": { "spine": "4.2.0" },
          "bones": [{ "name": "root" }],
          "slots": [{ "name": "s", "bone": "root", "attachment": "spark" }],
          "skins": [{
            "name": "default",
            "attachments": {
              "s": {
                "spark": {
                  "type": "region",
                  "path": "spark",
                  "width": 8,
                  "height": 8,
                  "sequence": { "count": 2, "start": 1, "digits": 1 }
                }
              }
            }
          }]
        }"#,
    )
    .unwrap();

    let asset_id = AssetId::new();
    let key = AssetKey::project("assets/fx.spine-json").unwrap();
    let analyze_req = ImportAnalyzeRequest::new(
        asset_id,
        key.clone(),
        source.to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([(key, asset_id)]),
    )
    .unwrap();
    let analysis = SpineImporter.analyze(&analyze_req).unwrap();
    let exec_req =
        acacia_import_test_support::test_execute_request(&SpineImporter, &analyze_req, &analysis, &root.join("cache"));
    let result = SpineImporter.execute(&exec_req, &mut ()).expect("execute must succeed");
    exec_req.validate_result(&result).unwrap();

    let skel_out = result
        .outputs
        .iter()
        .find(|o| o.type_name == Skeleton2D::TYPE_NAME)
        .unwrap();
    let decoded = decode_skeleton_2d(&std::fs::read(&skel_out.output_path).unwrap()).unwrap();
    assert_eq!(
        acacia_animation2d::engine::skeleton_sprite_dependencies(&decoded).len(),
        2
    );
    assert!(
        result
            .outputs
            .iter()
            .any(|o| o.subasset.as_deref() == Some("atlas/seq_0.acaciadata")),
        "heterogeneous sequence frames must emit a normalized untrimmed sequence atlas"
    );
}

#[test]
fn end_to_end_spine_skel_import_emits_decodable_assets() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    write_test_png(&root.join("bot.png"), 16, 16);
    std::fs::write(
        root.join("bot.atlas"),
        "bot.png\nsize: 16, 16\ncore\n  bounds: 0, 0, 8, 8\n",
    )
    .unwrap();

    let mut skel = Vec::new();
    skel.extend_from_slice(&0_i32.to_be_bytes());
    skel.extend_from_slice(&0_i32.to_be_bytes());
    skel.push(7);
    skel.extend_from_slice(b"4.2.22");
    for v in [0.0_f32, 0.0, 16.0, 16.0, 100.0] {
        skel.extend_from_slice(&v.to_be_bytes());
    }
    skel.push(0); // nonessential = false
    skel.push(1); // 1 string: "core"
    skel.push(5);
    skel.extend_from_slice(b"core");
    skel.push(1); // 1 bone: "root"
    skel.push(5);
    skel.extend_from_slice(b"root");
    for v in [0.0_f32, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 0.0] {
        skel.extend_from_slice(&v.to_be_bytes());
    }
    skel.extend_from_slice(&[0, 0]); // inherit Normal, skin_required false
    skel.push(1); // 1 slot: "s0"
    skel.push(3);
    skel.extend_from_slice(b"s0");
    skel.push(0); // bone 0
    skel.extend_from_slice(&[255, 255, 255, 255]);
    skel.extend_from_slice(&(-1_i32).to_be_bytes());
    skel.push(1); // attachment "core"
    skel.push(0); // blend Normal
    skel.extend_from_slice(&[0, 0, 0, 0]); // 0 constraints
    skel.extend_from_slice(&[1, 0, 1, 1, 0]); // default skin: 1 slot (0), 1 att ("core"), Region flags=0
    for v in [0.0_f32, 0.0, 1.0, 1.0, 8.0, 8.0] {
        skel.extend_from_slice(&v.to_be_bytes());
    }
    skel.extend_from_slice(&[0, 0, 0]); // 0 named skins, 0 events, 0 animations

    let source = root.join("bot.skel");
    std::fs::write(&source, &skel).unwrap();

    let asset_id = AssetId::new();
    let key = AssetKey::project("assets/bot.skel").unwrap();
    let analyze_req = ImportAnalyzeRequest::new(
        asset_id,
        key.clone(),
        source.to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([(key, asset_id)]),
    )
    .unwrap();
    let analysis = SpineImporter.analyze(&analyze_req).expect("skel analyze");
    let exec_req =
        acacia_import_test_support::test_execute_request(&SpineImporter, &analyze_req, &analysis, &root.join("cache"));
    let result = SpineImporter.execute(&exec_req, &mut ()).expect("skel execute");
    exec_req.validate_result(&result).unwrap();
    let skel_out = result
        .outputs
        .iter()
        .find(|o| o.type_name == Skeleton2D::TYPE_NAME)
        .expect("Skeleton2D output");
    let decoded = decode_skeleton_2d(&std::fs::read(&skel_out.output_path).unwrap()).unwrap();
    assert_eq!(acacia_animation2d::engine::skeleton_name(&decoded), "bot");
}

#[test]
fn rejects_oversized_normalized_sequence_sheet_dimensions() {
    use acacia_asset::{ImportRole, TextureFormatOverride};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    write_test_png(&root.join("fx.png"), 16, 16);
    std::fs::write(
        root.join("fx.atlas"),
        concat!(
            "fx.png\nsize: 16, 16\n",
            "spark1\n  bounds: 0, 0, 8, 8\n  orig: 16, 2147483649\n  offset: 0, 0\n  rotate: 0\n",
            "spark2\n  bounds: 8, 0, 4, 8\n  orig: 16, 2147483649\n  offset: 2, 0\n  rotate: 90\n",
        ),
    )
    .unwrap();
    let source = root.join("fx.spine-json");
    std::fs::write(
        &source,
        r#"{
          "skeleton": { "spine": "4.2.0" },
          "bones": [{ "name": "root" }],
          "slots": [{ "name": "s", "bone": "root", "attachment": "spark" }],
          "skins": [{
            "name": "default",
            "attachments": {
              "s": {
                "spark": {
                  "type": "region",
                  "path": "spark",
                  "width": 8,
                  "height": 8,
                  "sequence": { "count": 2, "start": 1, "digits": 1 }
                }
              }
            }
          }]
        }"#,
    )
    .unwrap();

    let target = ImportTarget::new(
        "linux",
        "x86_64",
        ImportRole::Client,
        TextureFormatOverride::Original,
        16,
    )
    .unwrap();
    let asset_id = AssetId::new();
    let key = AssetKey::project("assets/fx.spine-json").unwrap();
    let analyze_req = ImportAnalyzeRequest::new(
        asset_id,
        key.clone(),
        source.to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        target,
        BTreeMap::from([(key, asset_id)]),
    )
    .unwrap();
    let analysis = SpineImporter.analyze(&analyze_req).unwrap();
    let exec_req =
        acacia_import_test_support::test_execute_request(&SpineImporter, &analyze_req, &analysis, &root.join("cache"));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        SpineImporter.execute(&exec_req, &mut ())
    }));
    match outcome {
        Ok(Err(err)) => assert!(err.to_string().contains("sequence 'spark'"), "{err}"),
        other => panic!("oversized sequence sheet must return a clean import error without panicking, got {other:?}"),
    }
}

#[test]
fn rejects_region_outside_decoded_image_when_atlas_omits_page_size() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    write_test_png(&root.join("hero.png"), 16, 16);
    std::fs::write(root.join("hero.atlas"), "hero.png\nhero_cape\n  bounds: 12, 0, 8, 8\n").unwrap();
    let source = root.join("hero.spine-json");
    std::fs::write(
        &source,
        r#"{ "skeleton": { "spine": "4.2.0" }, "bones": [{ "name": "root" }] }"#,
    )
    .unwrap();

    let asset_id = AssetId::new();
    let key = AssetKey::project("assets/hero.spine-json").unwrap();
    let analyze_req = ImportAnalyzeRequest::new(
        asset_id,
        key.clone(),
        source.to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([(key, asset_id)]),
    )
    .unwrap();
    let analysis = SpineImporter.analyze(&analyze_req).unwrap();
    let exec_req =
        acacia_import_test_support::test_execute_request(&SpineImporter, &analyze_req, &analysis, &root.join("cache"));
    let err = SpineImporter
        .execute(&exec_req, &mut ())
        .expect_err("region outside decoded PNG bounds must fail")
        .to_string();
    assert!(err.contains("hero_cape"), "{err}");
}

#[test]
fn mixed_pma_and_straight_alpha_sequence_pages_do_not_double_premultiply() {
    use acacia_asset::{ImportRole, TextureFormatOverride};

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let p0: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_pixel(16, 16, Rgba([100, 60, 40, 128]));
    p0.save(root.join("p0.png")).unwrap();
    let p1: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_pixel(16, 16, Rgba([200, 120, 80, 128]));
    p1.save(root.join("p1.png")).unwrap();

    std::fs::write(
        root.join("fx.atlas"),
        concat!(
            "p0.png\nsize: 16, 16\npma: true\n",
            "spark1\n  bounds: 0, 0, 8, 8\n  offsets: 0, 0, 8, 8\n  rotate: 0\n\n",
            "p1.png\nsize: 16, 16\npma: false\n",
            "spark2\n  bounds: 0, 0, 8, 8\n  offsets: 0, 0, 8, 8\n  rotate: 90\n",
        ),
    )
    .unwrap();
    let source = root.join("fx.spine-json");
    std::fs::write(
        &source,
        r#"{
          "skeleton": { "spine": "4.2.0" },
          "bones": [{ "name": "root" }],
          "slots": [{ "name": "s", "bone": "root", "attachment": "spark" }],
          "skins": [{
            "name": "default",
            "attachments": {
              "s": {
                "spark": {
                  "type": "region",
                  "path": "spark",
                  "width": 8,
                  "height": 8,
                  "sequence": { "count": 2, "start": 1, "digits": 1 }
                }
              }
            }
          }]
        }"#,
    )
    .unwrap();

    let target = ImportTarget::new(
        "linux",
        "x86_64",
        ImportRole::Client,
        TextureFormatOverride::Original,
        256,
    )
    .unwrap();
    let asset_id = AssetId::new();
    let key = AssetKey::project("assets/fx.spine-json").unwrap();
    let analyze_req = ImportAnalyzeRequest::new(
        asset_id,
        key.clone(),
        source.to_string_lossy().into_owned(),
        root.to_string_lossy().into_owned(),
        ImporterSettings::empty(),
        target,
        BTreeMap::from([(key, asset_id)]),
    )
    .unwrap();
    let analysis = SpineImporter.analyze(&analyze_req).unwrap();
    let exec_req =
        acacia_import_test_support::test_execute_request(&SpineImporter, &analyze_req, &analysis, &root.join("cache"));
    let result = SpineImporter.execute(&exec_req, &mut ()).unwrap();

    let seq_tex_out = result
        .outputs
        .iter()
        .find(|o| o.subasset.as_deref() == Some("texture/seq_0.acaciadata"))
        .expect("normalized sequence texture");
    let atex = std::fs::read(&seq_tex_out.output_path).unwrap();
    let mip0 = &atex[28..];
    // Frame 0 at (0, 0) comes from p0.png (pma: true) -> must NOT be multiplied a second time!
    assert_eq!(&mip0[0..4], &[100, 60, 40, 128]);
    // Frame 1 at (8, 0) comes from p1.png (pma: false) -> must be premultiplied once!
    let f1 = &mip0[8 * 4..8 * 4 + 4];
    assert!(f1[0] < 200 && f1[1] < 120 && f1[2] < 80 && f1[3] == 128, "f1={f1:?}");
}
