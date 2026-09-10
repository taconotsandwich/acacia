use std::collections::BTreeMap;

use acacia_animation3d::clip::streaming::ClipStreamingSettings;
use acacia_animation3d::{ClipCompressionSettings, TransformErrorBounds};
use acacia_asset::{
    AssetRegistryError, ImporterSettingField, ImporterSettingType as Kind,
    ImporterSettingValue as Value,
};

pub(crate) fn schema() -> ImporterSettingField {
    let settings = ClipCompressionSettings::default();
    let defaults = acacia_binary::value::to_value(&settings).expect("compression defaults encode");
    let fields = BTreeMap::from([
        (
            "default_transform".into(),
            optional(
                transform(settings.default_transform),
                encode(settings.default_transform),
            ),
        ),
        ("default_morph".into(), limit(settings.default_morph)),
        (
            "root_motion".into(),
            optional(
                Kind::Object {
                    fields: BTreeMap::from([
                        (
                            "translation".into(),
                            limit(settings.root_motion.translation),
                        ),
                        (
                            "rotation_radians".into(),
                            limit(settings.root_motion.rotation_radians),
                        ),
                    ]),
                },
                encode(settings.root_motion),
            ),
        ),
        (
            "bone_tracks".into(),
            optional(
                Kind::Map {
                    value: Box::new(transform(settings.default_transform)),
                },
                Value::Table(BTreeMap::new()),
            ),
        ),
        (
            "morph_tracks".into(),
            optional(
                Kind::Map {
                    value: Box::new(float()),
                },
                Value::Table(BTreeMap::new()),
            ),
        ),
    ]);
    ImporterSettingField::new(
        optional(Kind::Object { fields }, defaults.clone()),
        defaults,
    )
    .expect("compression settings schema is valid")
}

pub(crate) fn decode(value: Option<&Value>) -> Result<ClipCompressionSettings, AssetRegistryError> {
    let settings: ClipCompressionSettings = match value {
        Some(value) => acacia_binary::value::from_value(value.clone()).map_err(|error| {
            AssetRegistryError::Import(format!("$.animation_compression: {error}"))
        })?,
        None => ClipCompressionSettings::default(),
    };
    settings
        .validate()
        .map_err(|error| AssetRegistryError::Import(format!("$.animation_compression: {error}")))?;
    Ok(settings)
}

pub(crate) fn streaming_schema() -> ImporterSettingField {
    let defaults = ClipStreamingSettings::default();
    let value = encode(defaults);
    ImporterSettingField::new(
        optional(
            Kind::Object {
                fields: BTreeMap::from([
                    (
                        "enabled".into(),
                        optional(Kind::Boolean, Value::Boolean(defaults.enabled)),
                    ),
                    (
                        "segment_seconds".into(),
                        optional(
                            Kind::Float {
                                minimum: Some(f64::from(f32::MIN_POSITIVE)),
                                maximum: Some(f64::from(f32::MAX)),
                            },
                            Value::Float(f64::from(defaults.segment_seconds)),
                        ),
                    ),
                ]),
            },
            value.clone(),
        ),
        value,
    )
    .expect("streaming defaults form a valid schema")
}

pub(crate) fn decode_streaming(
    value: Option<&Value>,
) -> Result<ClipStreamingSettings, AssetRegistryError> {
    let settings: ClipStreamingSettings = match value {
        Some(value) => acacia_binary::value::from_value(value.clone()).map_err(|error| {
            AssetRegistryError::Import(format!("$.animation_streaming: {error}"))
        })?,
        None => Default::default(),
    };
    settings
        .validate()
        .map_err(|error| AssetRegistryError::Import(format!("$.animation_streaming: {error}")))?;
    Ok(settings)
}

fn encode(value: impl serde::Serialize) -> Value {
    acacia_binary::value::to_value(value).expect("compression default encodes")
}
fn optional(value: Kind, default: Value) -> Kind {
    Kind::Optional {
        value: Box::new(value),
        default,
    }
}
fn float() -> Kind {
    Kind::Float {
        minimum: Some(0.0),
        maximum: Some(f64::from(f32::MAX)),
    }
}
fn limit(value: f32) -> Kind {
    optional(float(), Value::Float(f64::from(value)))
}
fn transform(value: TransformErrorBounds) -> Kind {
    Kind::Object {
        fields: BTreeMap::from([
            ("translation".into(), limit(value.translation)),
            ("rotation_radians".into(), limit(value.rotation_radians)),
            ("scale".into(), limit(value.scale)),
        ]),
    }
}

#[cfg(test)]
mod tests {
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
                    "3".into(),
                    Value::Table(BTreeMap::from([("translation".into(), Value::Float(0.0))])),
                )])),
            ),
        ]));
        let mut values = schema.defaults().values().clone();
        values.insert("animation_compression".into(), value);
        let authored = ImporterSettings::new(values).unwrap();
        schema.validate(&authored).unwrap();
        let decoded = decode(authored.get("animation_compression")).unwrap();
        assert_eq!(decoded.default_morph, 0.0);
        assert_eq!(decoded.bone_tracks[&3].translation, 0.0);
        assert_eq!(
            decoded.bone_tracks[&3].scale,
            TransformErrorBounds::default().scale
        );
    }
}
