use super::*;
use acacia_asset::{ImporterSettings, ImporterSettingsSchema};

#[test]
fn compression_settings_share_defaults_and_accept_typed_per_track_overrides() {
    let schema = ImporterSettingsSchema::new([("animation_compression", schema())]).unwrap();
    assert_eq!(
        decode(schema.defaults().get("animation_compression")).unwrap(),
        ClipCompressionSettings::default()
    );
    let value = acacia_binary::Value::Table(BTreeMap::from([
        ("default_morph".into(), Value::Float(0.0)),
        (
            "bone_tracks".into(),
            Value::Table(BTreeMap::from([(
                "spine".into(),
                Value::Table(BTreeMap::from([("translation".into(), Value::Float(0.0))])),
            )])),
        ),
        (
            "morph_tracks".into(),
            Value::Table(BTreeMap::from([("Head/smile".into(), Value::Float(0.0))])),
        ),
    ]));
    let mut values = schema.defaults().values().clone();
    values.insert("animation_compression".into(), value);
    let authored = ImporterSettings::new(values).unwrap();
    schema.validate(&authored).unwrap();
    let decoded = decode(authored.get("animation_compression")).unwrap();
    assert_eq!(decoded.default_morph, 0.0);
    assert_eq!(decoded.bone_tracks["spine"].translation, 0.0);
    assert_eq!(
        decoded.bone_tracks["spine"].scale,
        TransformErrorBounds::default().scale
    );
    assert_eq!(decoded.morph_tracks[&"Head/smile".parse().unwrap()], 0.0);

    let malformed = Value::Table(BTreeMap::from([(
        "morph_tracks".into(),
        Value::Table(BTreeMap::from([("a/b/c".into(), Value::Float(0.0))])),
    )]));
    let error = decode(Some(&malformed)).unwrap_err().to_string();
    assert!(
        error.contains("$.animation_compression") && error.contains(r#"key "a/b/c""#),
        "{error}"
    );
}
