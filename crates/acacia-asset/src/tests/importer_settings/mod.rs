use super::*;

fn field(setting_type: ImporterSettingType, default: Value) -> ImporterSettingField {
    ImporterSettingField::new(setting_type, default).expect("valid field")
}

fn schema() -> ImporterSettingsSchema {
    ImporterSettingsSchema::new([
        (
            "quality",
            field(
                ImporterSettingType::Integer {
                    minimum: Some(0),
                    maximum: Some(100),
                },
                Value::Integer(75),
            ),
        ),
        (
            "mode",
            field(
                ImporterSettingType::Choice {
                    values: vec!["fast".to_owned(), "quality".to_owned()],
                },
                Value::String("quality".to_owned()),
            ),
        ),
        (
            "options",
            field(
                ImporterSettingType::Object {
                    fields: BTreeMap::from([
                        ("enabled".to_owned(), ImporterSettingType::Boolean),
                        (
                            "weights".to_owned(),
                            ImporterSettingType::Array {
                                element: Box::new(ImporterSettingType::Float {
                                    minimum: Some(0.0),
                                    maximum: Some(1.0),
                                }),
                            },
                        ),
                    ]),
                },
                Value::Table(BTreeMap::from([
                    ("enabled".to_owned(), Value::Boolean(true)),
                    (
                        "weights".to_owned(),
                        Value::Array(vec![Value::Float(0.25), Value::Float(0.75)]),
                    ),
                ])),
            ),
        ),
    ])
    .expect("valid schema")
}

#[test]
fn settings_have_one_deterministic_canonical_encoding() {
    let first = ImporterSettings::new([
        ("z", Value::Float(-0.0)),
        (
            "nested",
            Value::Table(BTreeMap::from([
                ("b".to_owned(), Value::Integer(2)),
                ("a".to_owned(), Value::Integer(1)),
            ])),
        ),
        ("a", Value::Boolean(true)),
    ])
    .expect("valid settings");
    let second = ImporterSettings::new([
        ("a", Value::Boolean(true)),
        (
            "nested",
            Value::Table(BTreeMap::from([
                ("a".to_owned(), Value::Integer(1)),
                ("b".to_owned(), Value::Integer(2)),
            ])),
        ),
        ("z", Value::Float(0.0)),
    ])
    .expect("valid settings");

    assert_eq!(first, second);
    assert_eq!(first.canonical_bytes(), second.canonical_bytes());
    assert_eq!(
        String::from_utf8(first.canonical_bytes()).expect("JSON is UTF-8"),
        r#"{"a":true,"nested":{"a":1,"b":2},"z":0.0}"#
    );
}

#[test]
fn settings_reject_noncanonical_values() {
    assert!(matches!(
        ImporterSettings::new([(" bad", Value::Boolean(true))]),
        Err(ImporterSettingsError::InvalidKey { .. })
    ));
    assert!(matches!(
        ImporterSettings::new([("scale", Value::Float(f64::NAN))]),
        Err(ImporterSettingsError::NonFiniteFloat { .. })
    ));
    assert!(matches!(
        ImporterSettings::new([("timestamp", Value::Datetime("today".to_owned()))]),
        Err(ImporterSettingsError::DatetimeValue { .. })
    ));
}

#[test]
fn schema_defaults_are_complete_and_valid() {
    let schema = schema();
    let defaults = schema.defaults();

    assert_eq!(defaults.values().len(), 3);
    assert_eq!(defaults.get("quality"), Some(&Value::Integer(75)));
    schema.validate(&defaults).expect("defaults validate");
}

#[test]
fn optional_object_fields_accept_absence_and_validate_present_values() {
    let schema = ImporterSettingsSchema::new([(
        "material",
        field(
            ImporterSettingType::Object {
                fields: BTreeMap::from([
                    ("enabled".to_owned(), ImporterSettingType::Boolean),
                    (
                        "mask".to_owned(),
                        ImporterSettingType::Optional {
                            value: Box::new(ImporterSettingType::String),
                            default: Value::String(String::new()),
                        },
                    ),
                ]),
            },
            Value::Table(BTreeMap::from([("enabled".to_owned(), Value::Boolean(true))])),
        ),
    )])
    .expect("valid optional field schema");

    schema.validate(&schema.defaults()).expect("absence is valid");

    let present = ImporterSettings::new([(
        "material",
        Value::Table(BTreeMap::from([
            ("enabled".to_owned(), Value::Boolean(true)),
            ("mask".to_owned(), Value::String("mask.png".to_owned())),
        ])),
    )])
    .expect("canonical settings");
    schema.validate(&present).expect("present value is valid");

    let invalid = ImporterSettings::new([(
        "material",
        Value::Table(BTreeMap::from([
            ("enabled".to_owned(), Value::Boolean(true)),
            ("mask".to_owned(), Value::Boolean(false)),
        ])),
    )])
    .expect("canonical settings");
    assert!(matches!(
        schema.validate(&invalid),
        Err(ImporterSettingsError::TypeMismatch { ref path, .. })
            if path == "$.material.mask"
    ));

    let encoded = serde_json::to_vec(&schema).expect("serialize optional schema");
    let decoded: ImporterSettingsSchema = serde_json::from_slice(&encoded).expect("deserialize optional schema");
    assert_eq!(decoded, schema);

    let root_schema = ImporterSettingsSchema::new([(
        "mask",
        field(
            ImporterSettingType::Optional {
                value: Box::new(ImporterSettingType::String),
                default: Value::String(String::new()),
            },
            Value::String(String::new()),
        ),
    )])
    .expect("valid root optional field schema");
    root_schema
        .validate(&ImporterSettings::empty())
        .expect("root optional field may be absent");
}

#[test]
fn materializing_optional_defaults_is_recursive_canonical_and_idempotent() {
    let optional_string = || ImporterSettingType::Optional {
        value: Box::new(ImporterSettingType::String),
        default: Value::String(String::new()),
    };
    let schema = ImporterSettingsSchema::new([
        (
            "label",
            field(
                ImporterSettingType::Optional {
                    value: Box::new(ImporterSettingType::String),
                    default: Value::String("derived".to_owned()),
                },
                Value::String("derived".to_owned()),
            ),
        ),
        (
            "materials",
            field(
                ImporterSettingType::Map {
                    value: Box::new(ImporterSettingType::Object {
                        fields: BTreeMap::from([
                            ("name".to_owned(), ImporterSettingType::String),
                            ("mask".to_owned(), optional_string()),
                        ]),
                    }),
                },
                Value::Table(BTreeMap::new()),
            ),
        ),
        (
            "layers",
            field(
                ImporterSettingType::Array {
                    element: Box::new(ImporterSettingType::Object {
                        fields: BTreeMap::from([
                            ("enabled".to_owned(), ImporterSettingType::Boolean),
                            (
                                "tag".to_owned(),
                                ImporterSettingType::Optional {
                                    value: Box::new(ImporterSettingType::String),
                                    default: Value::String("base".to_owned()),
                                },
                            ),
                        ]),
                    }),
                },
                Value::Array(Vec::new()),
            ),
        ),
    ])
    .expect("valid recursive schema");
    let sparse = ImporterSettings::new([
        (
            "materials",
            Value::Table(BTreeMap::from([(
                "body".to_owned(),
                Value::Table(BTreeMap::from([("name".to_owned(), Value::String("Body".to_owned()))])),
            )])),
        ),
        (
            "layers",
            Value::Array(vec![Value::Table(BTreeMap::from([(
                "enabled".to_owned(),
                Value::Boolean(true),
            )]))]),
        ),
    ])
    .expect("canonical sparse settings");
    let expected = ImporterSettings::new([
        ("label", Value::String("derived".to_owned())),
        (
            "materials",
            Value::Table(BTreeMap::from([(
                "body".to_owned(),
                Value::Table(BTreeMap::from([
                    ("name".to_owned(), Value::String("Body".to_owned())),
                    ("mask".to_owned(), Value::String(String::new())),
                ])),
            )])),
        ),
        (
            "layers",
            Value::Array(vec![Value::Table(BTreeMap::from([
                ("enabled".to_owned(), Value::Boolean(true)),
                ("tag".to_owned(), Value::String("base".to_owned())),
            ]))]),
        ),
    ])
    .expect("canonical complete settings");

    let materialized = schema
        .materialize_optional_defaults(&sparse)
        .expect("materialize declared defaults");
    assert_eq!(materialized, expected);
    assert_eq!(materialized.canonical_bytes(), expected.canonical_bytes());
    assert_eq!(
        schema
            .materialize_optional_defaults(&materialized)
            .expect("materialization is idempotent"),
        materialized
    );
}

#[test]
fn materializing_defaults_still_rejects_required_and_unknown_fields() {
    let schema = schema();
    let missing = ImporterSettings::new([
        ("mode", schema.defaults().get("mode").expect("mode default").clone()),
        (
            "options",
            schema.defaults().get("options").expect("options default").clone(),
        ),
    ])
    .expect("canonical incomplete settings");
    assert!(matches!(
        schema.materialize_optional_defaults(&missing),
        Err(ImporterSettingsError::MissingField { ref path }) if path == "$.quality"
    ));

    let mut unknown_values = schema.defaults().values().clone();
    unknown_values.insert("other".to_owned(), Value::Boolean(false));
    let unknown = ImporterSettings::new(unknown_values).expect("canonical unknown settings");
    assert!(matches!(
        schema.materialize_optional_defaults(&unknown),
        Err(ImporterSettingsError::UnknownField { ref path }) if path == "$.other"
    ));
}

#[test]
fn schema_rejects_missing_unknown_and_invalid_values() {
    let schema = schema();
    let missing = ImporterSettings::new([
        ("mode", Value::String("quality".to_owned())),
        (
            "options",
            schema.defaults().get("options").expect("options default").clone(),
        ),
    ])
    .expect("canonical settings");
    assert!(matches!(
        schema.validate(&missing),
        Err(ImporterSettingsError::MissingField { ref path }) if path == "$.quality"
    ));

    let mut unknown_values = schema.defaults().values().clone();
    unknown_values.insert("other".to_owned(), Value::Boolean(false));
    let unknown = ImporterSettings::new(unknown_values).expect("canonical settings");
    assert!(matches!(
        schema.validate(&unknown),
        Err(ImporterSettingsError::UnknownField { ref path }) if path == "$.other"
    ));

    let mut invalid_values = schema.defaults().values().clone();
    invalid_values.insert("quality".to_owned(), Value::Integer(101));
    let invalid = ImporterSettings::new(invalid_values).expect("canonical settings");
    assert!(matches!(
        schema.validate(&invalid),
        Err(ImporterSettingsError::OutOfRange { ref path }) if path == "$.quality"
    ));

    let mut invalid_values = schema.defaults().values().clone();
    invalid_values.insert("mode".to_owned(), Value::String("unknown".to_owned()));
    let invalid = ImporterSettings::new(invalid_values).expect("canonical settings");
    assert!(matches!(
        schema.validate(&invalid),
        Err(ImporterSettingsError::InvalidChoice { ref path, .. }) if path == "$.mode"
    ));
}

#[test]
fn schema_rejects_invalid_declarations() {
    let invalid_range = ImporterSettingField::new(
        ImporterSettingType::Integer {
            minimum: Some(10),
            maximum: Some(1),
        },
        Value::Integer(5),
    );
    assert!(matches!(
        invalid_range,
        Err(ImporterSettingsError::InvalidSchema { .. })
    ));

    let duplicate_choice = ImporterSettingField::new(
        ImporterSettingType::Choice {
            values: vec!["same".to_owned(), "same".to_owned()],
        },
        Value::String("same".to_owned()),
    );
    assert!(matches!(
        duplicate_choice,
        Err(ImporterSettingsError::InvalidSchema { .. })
    ));
}

#[test]
fn schema_keys_are_lowercase_snake_case_at_every_level() {
    let accepted =
        ImporterSettingsSchema::new([("mip_level_2", ImporterSettingField::boolean(true))]).expect("snake-case key");
    assert!(accepted.fields().contains_key("mip_level_2"));

    for key in ["Srgb", "2x", "_hidden", "mip-level", "mip level", ""] {
        assert_eq!(
            ImporterSettingsSchema::new([(key, ImporterSettingField::boolean(true))]),
            Err(ImporterSettingsError::InvalidKey {
                path: "$".to_owned(),
                key: key.to_owned(),
            }),
            "{key:?}"
        );
    }

    let nested = ImporterSettingField::new(
        ImporterSettingType::Object {
            fields: BTreeMap::from([("Gamma".to_owned(), ImporterSettingType::Boolean)]),
        },
        Value::Table(BTreeMap::from([("Gamma".to_owned(), Value::Boolean(true))])),
    );
    assert_eq!(
        nested,
        Err(ImporterSettingsError::InvalidKey {
            path: "$".to_owned(),
            key: "Gamma".to_owned(),
        })
    );
}

#[test]
fn serde_round_trip_preserves_the_canonical_object() {
    let settings = schema().defaults();
    let encoded = serde_json::to_vec(&settings).expect("serialize settings");
    let decoded: ImporterSettings = serde_json::from_slice(&encoded).expect("deserialize settings");

    assert_eq!(decoded, settings);
    let error = serde_json::from_str::<ImporterSettings>(r#"["not","an","object"]"#).expect_err("root array must fail");
    assert!(error.to_string().contains("importer settings root must be an object"));
}

#[test]
fn schema_serde_is_strict_and_round_trips_the_same_types() {
    let schema = schema();
    let encoded = serde_json::to_vec(&schema).expect("serialize schema");
    let decoded: ImporterSettingsSchema = serde_json::from_slice(&encoded).expect("deserialize schema");
    assert_eq!(decoded, schema);

    let unknown = r#"{"field":{"setting_type":{"type":"boolean","unexpected":true},"default":true}}"#;
    assert!(serde_json::from_str::<ImporterSettingsSchema>(unknown).is_err());

    let invalid_bound = r#"{"field":{"setting_type":{"type":"integer","maximum":"ten"},"default":5}}"#;
    assert!(serde_json::from_str::<ImporterSettingsSchema>(invalid_bound).is_err());

    let duplicate = r#"{"field":{"setting_type":{"type":"boolean"},"default":true},"field":{"setting_type":{"type":"boolean"},"default":false}}"#;
    assert!(serde_json::from_str::<ImporterSettingsSchema>(duplicate).is_err());
}

#[test]
fn homogeneous_map_accepts_user_keys_and_validates_every_value() {
    let overrides = field(
        ImporterSettingType::Map {
            value: Box::new(ImporterSettingType::Integer {
                minimum: Some(0),
                maximum: Some(10),
            }),
        },
        Value::Table(BTreeMap::new()),
    );
    let schema = ImporterSettingsSchema::new([("material_overrides", overrides)]).expect("valid schema");
    let settings = ImporterSettings::new([(
        "material_overrides",
        Value::Table(BTreeMap::from([
            ("Body Material".to_owned(), Value::Integer(4)),
            ("Material.001".to_owned(), Value::Integer(7)),
        ])),
    )])
    .expect("canonical map settings");
    schema.validate(&settings).expect("map values validate");

    let invalid = ImporterSettings::new([(
        "material_overrides",
        Value::Table(BTreeMap::from([("Material.001".to_owned(), Value::Integer(11))])),
    )])
    .expect("canonical map settings");
    assert!(matches!(
        schema.validate(&invalid),
        Err(ImporterSettingsError::OutOfRange { ref path })
            if path == "$.material_overrides.Material.001"
    ));
}

#[test]
fn a_versioned_schema_keeps_its_version_out_of_the_editable_fields() {
    let schema = ImporterSettingsSchema::new_versioned([(
        "quality",
        field(
            ImporterSettingType::Integer {
                minimum: Some(0),
                maximum: Some(100),
            },
            Value::Integer(75),
        ),
    )])
    .expect("valid versioned schema");

    let defaults = schema.defaults();
    assert_eq!(
        schema
            .editable_fields()
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>(),
        ["quality"]
    );
    schema.validate(&defaults).expect("default settings validate");

    let encoded = serde_json::to_vec(&schema).expect("serialize versioned schema");
    let decoded: ImporterSettingsSchema = serde_json::from_slice(&encoded).expect("deserialize versioned schema");
    assert_eq!(decoded, schema);
}

#[test]
fn settings_version_is_checked_before_future_fields() {
    let schema =
        ImporterSettingsSchema::new_versioned([("enabled", field(ImporterSettingType::Boolean, Value::Boolean(true)))])
            .expect("valid versioned schema");
    const UNSUPPORTED: i64 = INITIAL_SETTINGS_VERSION + 1;
    let future = ImporterSettings::new([
        ("settings_version", Value::Integer(UNSUPPORTED)),
        ("enabled", Value::Boolean(true)),
        ("future_field", Value::String("new".to_owned())),
    ])
    .expect("canonical future settings");

    let error = schema.validate(&future).unwrap_err();
    assert_eq!(
        error,
        ImporterSettingsError::UnsupportedVersion {
            actual: UNSUPPORTED,
            expected: INITIAL_SETTINGS_VERSION,
        }
    );
    assert_eq!(
        error.to_string(),
        format!("importer settings: unsupported version {UNSUPPORTED}; expected {INITIAL_SETTINGS_VERSION}")
    );
}

#[test]
fn setting_field_serde_round_trip_preserves_inspector_metadata() {
    let schema = ImporterSettingsSchema::new([
        (
            "scale",
            ImporterSettingField::float(1.0, Some(0.1), Some(10.0))
                .expect("valid float field")
                .with_label("Import Scale")
                .with_tooltip("Scale factor applied during import."),
        ),
        ("secret", ImporterSettingField::boolean(false).with_hidden(true)),
    ])
    .expect("valid schema");

    let encoded = serde_json::to_vec(&schema).expect("serialize schema");
    let decoded: ImporterSettingsSchema = serde_json::from_slice(&encoded).expect("deserialize schema");
    assert_eq!(decoded, schema);
    let scale = decoded.fields().get("scale").expect("scale field");
    assert_eq!(scale.label(), Some("Import Scale"));
    assert_eq!(scale.tooltip(), Some("Scale factor applied during import."));
    assert!(!scale.is_hidden());
    let secret = decoded.fields().get("secret").expect("secret field");
    assert_eq!(secret.label(), None);
    assert_eq!(secret.tooltip(), None);
    assert!(secret.is_hidden());
}
