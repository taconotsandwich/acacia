use super::*;
use acacia_asset::{AssetKey, ImportAnalyzeRequest, ImportTarget};
use std::collections::BTreeMap;

#[derive(Debug, serde::Deserialize)]
struct Direction {
    #[serde(deserialize_with = "playback_direction")]
    value: PlaybackDirection,
}

fn direction(value: &str) -> Result<PlaybackDirection, toml::de::Error> {
    toml::from_str::<Direction>(&format!("value = {value}")).map(|parsed| parsed.value)
}

#[test]
fn playback_direction_keeps_its_declared_variant_table_and_errors() {
    for written in ["\"PingPong\"", "\"ping_pong\"", "1"] {
        assert_eq!(
            direction(written).unwrap(),
            PlaybackDirection::PingPong,
            "{written}"
        );
    }
    assert_eq!(
        direction("\"PingPongReverse\"").unwrap(),
        PlaybackDirection::PingPongReverse
    );
    assert_eq!(direction("0").unwrap(), PlaybackDirection::Forward);

    for (written, message) in [
        (
            "\"pingpong\"",
            "'pingpong' is not a PlaybackDirection variant",
        ),
        (
            "\"PINGPONG\"",
            "'PINGPONG' is not a PlaybackDirection variant",
        ),
        ("\"1\"", "'1' is not a PlaybackDirection variant"),
        ("4", "4 is not a declared PlaybackDirection value"),
        ("-1", "-1 is not a declared PlaybackDirection value"),
        ("1.0", "PlaybackDirection variant name"),
        ("true", "PlaybackDirection variant name"),
    ] {
        let error = direction(written).expect_err(written).to_string();
        assert!(error.contains(message), "{written}: {error}");
    }
}

#[test]
fn document_requires_canonical_playback_fields() {
    let frame = "[[frames]]\nsprite = \"hero.png#sprite/idle\"\nduration = 0.1\n";
    let missing_repeat = format!(
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
         schema = \"acacia.sprite_animation_clip\"\n\
         direction = \"forward\"\n\
         {frame}"
    );
    let missing_direction = format!(
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
         schema = \"acacia.sprite_animation_clip\"\n\
         repeat_count = 0\n\
         {frame}"
    );
    let unknown_loop_mode = format!(
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
         schema = \"acacia.sprite_animation_clip\"\n\
         repeat_count = 0\n\
         direction = \"forward\"\n\
         loop_mode = \"Loop\"\n\
         {frame}"
    );

    assert!(toml::from_str::<SpriteAnimationClipDocument>(&missing_repeat).is_err());
    assert!(toml::from_str::<SpriteAnimationClipDocument>(&missing_direction).is_err());
    assert!(toml::from_str::<SpriteAnimationClipDocument>(&unknown_loop_mode).is_err());
}

#[test]
fn document_requires_exactly_one_duration_per_frame() {
    let missing_duration = "type = \"acacia.animation2d.spriteanimationclip\"\n\
                            schema = \"acacia.sprite_animation_clip\"\n\
                            repeat_count = 0\n\
                            direction = \"forward\"\n\
                            [[frames]]\n\
                            sprite = \"hero.png#sprite/idle\"\n";
    let uniform_duration_field = "type = \"acacia.animation2d.spriteanimationclip\"\n\
                                  schema = \"acacia.sprite_animation_clip\"\n\
                                  frame_duration = 0.1\n\
                                  repeat_count = 0\n\
                                  direction = \"forward\"\n\
                                  [[frames]]\n\
                                  sprite = \"hero.png#sprite/idle\"\n\
                                  duration = 0.1\n";

    assert!(toml::from_str::<SpriteAnimationClipDocument>(missing_duration).is_err());
    assert!(toml::from_str::<SpriteAnimationClipDocument>(uniform_duration_field).is_err());
}

#[test]
fn importer_rejects_noncanonical_schema_identity() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("wrong-schema.acaciadata");
    std::fs::write(
        &source,
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
         schema = \"other.sprite_animation_clip\"\n\
         repeat_count = 0\n\
         direction = \"forward\"\n\
         [[frames]]\n\
         sprite = \"hero.png#sprite/idle\"\n\
         duration = 0.1\n",
    )
    .unwrap();
    let context = acacia_import_test_support::requests::execute_request(
        acacia_core::AssetId::new(),
        source.to_string_lossy().to_string(),
        dir.path().join("cache").to_string_lossy().to_string(),
        acacia_asset::ImporterSettings::empty(),
    );
    let text = std::fs::read_to_string(&source).unwrap();
    let source = AcaciaDataSource::parse(context.source_path(), &text).unwrap();

    let error = SpriteAnimationClipImporter
        .execute(&context, source)
        .expect_err("noncanonical schema identity must be rejected");

    assert_eq!(error.import_field(), Some("schema"), "{error}");
    assert!(
        error
            .to_string()
            .contains("must be acacia.sprite_animation_clip"),
        "{error}"
    );
}

#[test]
fn importer_names_the_frame_whose_sprite_is_no_asset() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("clip.acaciadata");
    std::fs::write(
        &path,
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
         schema = \"acacia.sprite_animation_clip\"\n\
         repeat_count = 0\n\
         direction = \"forward\"\n\
         [[frames]]\n\
         sprite = \"project://assets/hero.png\"\n\
         duration = 0.1\n",
    )
    .unwrap();
    let id = acacia_core::AssetId::new();
    let key = AssetKey::project("assets/clip.acaciadata").unwrap();
    let request = ImportAnalyzeRequest::new(
        id,
        key.clone(),
        path.to_string_lossy().into_owned(),
        dir.path().to_string_lossy().into_owned(),
        acacia_asset::ImporterSettings::empty(),
        ImportTarget::default(),
        BTreeMap::from([(key, id)]),
    )
    .unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let source = AcaciaDataSource::parse(request.source_path(), &text).unwrap();

    let error = SpriteAnimationClipImporter
        .analyze(&request, source)
        .unwrap_err();

    assert_eq!(error.import_field(), Some("frames[0].sprite"), "{error}");
}
