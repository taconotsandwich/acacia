use std::collections::BTreeMap;

use acacia_asset::{ImporterSettingField, ImporterSettingType, ImporterSettings, ImporterSettingsSchema};

use super::{ResolvedImportSettings, render_import_settings};

#[test]
fn renderer_flattens_objects_and_assigns_deterministic_widget_contracts() {
    let schema = ImporterSettingsSchema::new([
        (
            "compression",
            ImporterSettingField::new(
                ImporterSettingType::Object {
                    fields: BTreeMap::from([
                        ("enabled".to_string(), ImporterSettingType::Boolean),
                        (
                            "mode".to_string(),
                            ImporterSettingType::Choice {
                                values: vec!["lossless".to_string(), "fast".to_string()],
                            },
                        ),
                    ]),
                },
                acacia_binary::Value::Table(BTreeMap::from([
                    ("enabled".to_string(), acacia_binary::Value::Boolean(true)),
                    ("mode".to_string(), acacia_binary::Value::String("lossless".to_string())),
                ])),
            )
            .unwrap(),
        ),
        (
            "limit",
            ImporterSettingField::new(
                ImporterSettingType::Integer {
                    minimum: Some(0),
                    maximum: None,
                },
                acacia_binary::Value::Integer(4),
            )
            .unwrap(),
        ),
        (
            "offset",
            ImporterSettingField::new(
                ImporterSettingType::Integer {
                    minimum: Some(-4),
                    maximum: Some(4),
                },
                acacia_binary::Value::Integer(-1),
            )
            .unwrap(),
        ),
    ])
    .unwrap();
    let settings = schema.defaults();
    let binding = ResolvedImportSettings {
        importer_id: "test",
        schema: &schema,
        settings: &settings,
    };

    let rows = render_import_settings(&binding).unwrap();
    let contracts = rows
        .iter()
        .map(|row| {
            (
                row.group.as_str(),
                row.name.as_str(),
                row.field_key.as_str(),
                row.editor_kind.as_str(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        contracts,
        [
            ("Import", "Compression / Enabled", "/compression/enabled", "bool"),
            ("Import", "Compression / Mode", "/compression/mode", "enum"),
            ("Import", "Limit", "/limit", "int"),
            ("Import", "Offset", "/offset", "text"),
        ]
    );
    assert_eq!(rows[1].enum_variants, ["lossless", "fast"]);
}

#[test]
fn renderer_uses_strict_compact_json_for_array_and_map_settings() {
    let schema = ImporterSettingsSchema::new([
        (
            "channels",
            ImporterSettingField::new(
                ImporterSettingType::Array {
                    element: Box::new(ImporterSettingType::String),
                },
                acacia_binary::Value::Array(vec![
                    acacia_binary::Value::String("r".to_string()),
                    acacia_binary::Value::String("g".to_string()),
                ]),
            )
            .unwrap(),
        ),
        (
            "weights",
            ImporterSettingField::new(
                ImporterSettingType::Map {
                    value: Box::new(ImporterSettingType::Float {
                        minimum: Some(0.0),
                        maximum: None,
                    }),
                },
                acacia_binary::Value::Table(BTreeMap::from([("idle".to_string(), acacia_binary::Value::Float(0.5))])),
            )
            .unwrap(),
        ),
    ])
    .unwrap();
    let settings = schema.defaults();
    let binding = ResolvedImportSettings {
        importer_id: "test",
        schema: &schema,
        settings: &settings,
    };

    let rows = render_import_settings(&binding).unwrap();
    assert_eq!(rows[0].value, r#"["r","g"]"#);
    assert_eq!(rows[1].value, r#"{"idle":0.5}"#);
    assert!(rows.iter().all(|row| row.editor_kind == "text"));
}

#[test]
fn renderer_rejects_incomplete_settings_instead_of_merging_defaults() {
    let schema = ImporterSettingsSchema::new([(
        "enabled",
        ImporterSettingField::new(ImporterSettingType::Boolean, acacia_binary::Value::Boolean(true)).unwrap(),
    )])
    .unwrap();
    let settings = ImporterSettings::empty();
    let binding = ResolvedImportSettings {
        importer_id: "test",
        schema: &schema,
        settings: &settings,
    };

    assert!(render_import_settings(&binding).is_err());
}

#[test]
fn renderer_exposes_an_absent_optional_leaf_with_its_declared_default() {
    let schema = ImporterSettingsSchema::new([(
        "material",
        ImporterSettingField::new(
            ImporterSettingType::Object {
                fields: BTreeMap::from([(
                    "mask_texture".to_string(),
                    ImporterSettingType::Optional {
                        value: Box::new(ImporterSettingType::String),
                        default: acacia_binary::Value::String(String::new()),
                    },
                )]),
            },
            acacia_binary::Value::Table(BTreeMap::new()),
        )
        .unwrap(),
    )])
    .unwrap();
    let settings = schema.defaults();
    let binding = ResolvedImportSettings {
        importer_id: "test",
        schema: &schema,
        settings: &settings,
    };

    let rows = render_import_settings(&binding).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].field_key, "/material/mask_texture");
    assert_eq!(rows[0].value, "");
    assert!(rows[0].editable);
}

#[test]
fn renderer_applies_field_label_tooltip_and_hidden_metadata() {
    let schema = ImporterSettingsSchema::new([
        (
            "scale",
            ImporterSettingField::float(1.0, Some(0.1), Some(10.0))
                .unwrap()
                .with_label("Import Scale")
                .with_tooltip("Scale applied to imported geometry."),
        ),
        (
            "internal_tag",
            ImporterSettingField::new(
                ImporterSettingType::String,
                acacia_binary::Value::String("hidden".to_string()),
            )
            .unwrap()
            .with_hidden(true),
        ),
    ])
    .unwrap();
    let settings = schema.defaults();
    let binding = ResolvedImportSettings {
        importer_id: "test",
        schema: &schema,
        settings: &settings,
    };

    let rows = render_import_settings(&binding).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].field_key, "/scale");
    assert_eq!(rows[0].name, "Import Scale");
    assert_eq!(rows[0].hints.tooltip, "Scale applied to imported geometry.");
}
