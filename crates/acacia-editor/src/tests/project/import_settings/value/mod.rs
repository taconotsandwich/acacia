use std::collections::BTreeMap;

use acacia_asset::{ImporterSettingField, ImporterSettingType, ImporterSettingValue};

use super::{parse_editor_value, parse_json_pointer, setting_type_at_pointer};

#[test]
fn json_pointer_parser_decodes_rfc_escapes_and_rejects_invalid_keys() {
    assert_eq!(
        parse_json_pointer("/nested/a~1b/~0value").unwrap(),
        ["nested", "a/b", "~value"]
    );
    assert!(parse_json_pointer("").is_err());
    assert!(parse_json_pointer("nested/value").is_err());
    assert!(parse_json_pointer("/nested/~2").is_err());
}

#[test]
fn schema_lookup_traverses_only_declared_objects() {
    let schema = acacia_asset::ImporterSettingsSchema::new([(
        "compression",
        ImporterSettingField::new(
            ImporterSettingType::Object {
                fields: BTreeMap::from([(
                    "quality".to_string(),
                    ImporterSettingType::Integer {
                        minimum: Some(0),
                        maximum: Some(100),
                    },
                )]),
            },
            ImporterSettingValue::Table(BTreeMap::from([(
                "quality".to_string(),
                ImporterSettingValue::Integer(80),
            )])),
        )
        .unwrap(),
    )])
    .unwrap();

    assert!(matches!(
        setting_type_at_pointer(&schema, "/compression/quality").unwrap(),
        ImporterSettingType::Integer { .. }
    ));
    assert!(setting_type_at_pointer(&schema, "/compression/missing").is_err());
    assert!(setting_type_at_pointer(&schema, "/compression/quality/value").is_err());
}

#[test]
fn schema_lookup_traverses_arbitrary_map_keys_into_declared_values() {
    let material_type = ImporterSettingType::Object {
        fields: BTreeMap::from([(
            "rim_mask_texture".to_string(),
            ImporterSettingType::Optional {
                value: Box::new(ImporterSettingType::String),
                default: ImporterSettingValue::String(String::new()),
            },
        )]),
    };
    let schema = acacia_asset::ImporterSettingsSchema::new([(
        "materials",
        ImporterSettingField::new(
            ImporterSettingType::Map {
                value: Box::new(material_type),
            },
            ImporterSettingValue::Table(BTreeMap::new()),
        )
        .unwrap(),
    )])
    .unwrap();

    assert!(matches!(
        setting_type_at_pointer(&schema, "/materials/LapBody/rim_mask_texture").unwrap(),
        ImporterSettingType::Optional { .. }
    ));
    assert!(matches!(
        setting_type_at_pointer(&schema, "/materials/Lap~1Body/rim_mask_texture").unwrap(),
        ImporterSettingType::Optional { .. }
    ));
    assert!(setting_type_at_pointer(&schema, "/materials/LapBody/missing").is_err());
    assert!(setting_type_at_pointer(&schema, "/materials/LapBody/rim_mask_texture/value").is_err());
}

#[test]
fn editor_values_are_parsed_and_validated_by_the_declared_type() {
    let choice = ImporterSettingType::Choice {
        values: vec!["nearest".to_string(), "linear".to_string()],
    };
    assert_eq!(
        parse_editor_value(&choice, "linear").unwrap(),
        ImporterSettingValue::String("linear".to_string())
    );
    assert!(parse_editor_value(&choice, "cubic").is_err());

    let array = ImporterSettingType::Array {
        element: Box::new(ImporterSettingType::Integer {
            minimum: Some(0),
            maximum: None,
        }),
    };
    assert!(parse_editor_value(&array, "[0,2,4]").is_ok());
    assert!(parse_editor_value(&array, "[0,-1]").is_err());
    assert!(parse_editor_value(&array, "0,2,4").is_err());

    let optional_string = ImporterSettingType::Optional {
        value: Box::new(ImporterSettingType::String),
        default: ImporterSettingValue::String(String::new()),
    };
    assert_eq!(
        parse_editor_value(&optional_string, "project://mask.png").unwrap(),
        ImporterSettingValue::String("project://mask.png".to_string())
    );
}
