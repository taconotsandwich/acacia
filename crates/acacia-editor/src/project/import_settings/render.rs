use acacia_asset::{
    ImporterSettingType, ImporterSettingValue, ImporterSettings, ImporterSettingsSchema,
};

use crate::state::InspectorField;

use super::binding::ResolvedImportSettings;
use super::value::format_editor_value;

const IMPORT_GROUP: &str = "Import";

pub(super) fn render_import_settings(
    binding: &ResolvedImportSettings<'_>,
) -> Result<Vec<InspectorField>, String> {
    binding.schema.validate(binding.settings).map_err(|error| {
        format!(
            "invalid settings bound to importer '{}': {error}",
            binding.importer_id
        )
    })?;

    render_schema(binding.schema, binding.settings)
}

fn render_schema(
    schema: &ImporterSettingsSchema,
    settings: &ImporterSettings,
) -> Result<Vec<InspectorField>, String> {
    let mut rows = Vec::new();
    for (key, field) in schema.fields() {
        let value = settings
            .get(key)
            .ok_or_else(|| format!("complete importer settings are missing '/{key}'"))?;
        let path = vec![key.as_str()];
        render_setting(
            &mut rows,
            &path,
            &json_pointer(&path),
            field.setting_type(),
            value,
        )?;
    }
    Ok(rows)
}

fn render_setting(
    rows: &mut Vec<InspectorField>,
    label_path: &[&str],
    pointer: &str,
    setting_type: &ImporterSettingType,
    value: &ImporterSettingValue,
) -> Result<(), String> {
    if let ImporterSettingType::Object { fields } = setting_type {
        let ImporterSettingValue::Table(values) = value else {
            return Err(format!(
                "importer setting '{pointer}' does not match its object schema"
            ));
        };
        for (key, nested_type) in fields {
            let nested_value = values.get(key).ok_or_else(|| {
                format!("complete importer settings are missing '{pointer}/{key}'")
            })?;
            let mut nested_label_path = label_path.to_vec();
            nested_label_path.push(key);
            let nested_pointer = format!("{pointer}/{}", escape_pointer_segment(key));
            render_setting(
                rows,
                &nested_label_path,
                &nested_pointer,
                nested_type,
                nested_value,
            )?;
        }
        return Ok(());
    }

    let (editor_kind, enum_variants) = editor_contract(setting_type);
    let mut row = InspectorField::new(
        IMPORT_GROUP,
        label_path
            .iter()
            .map(|segment| humanize(segment))
            .collect::<Vec<_>>()
            .join(" / "),
        format_editor_value(setting_type, value)?,
    );
    row.editable = true;
    row.field_key = pointer.to_string();
    row.editor_kind = editor_kind.to_string();
    row.enum_variants = enum_variants;
    rows.push(row);
    Ok(())
}

fn editor_contract(setting_type: &ImporterSettingType) -> (&'static str, Vec<String>) {
    match setting_type {
        ImporterSettingType::Boolean => ("bool", Vec::new()),
        ImporterSettingType::Choice { values } => ("enum", values.clone()),
        ImporterSettingType::Integer {
            minimum: Some(minimum),
            ..
        } if *minimum >= 0 => ("int", Vec::new()),
        ImporterSettingType::Integer { .. }
        | ImporterSettingType::Float { .. }
        | ImporterSettingType::String
        | ImporterSettingType::Array { .. }
        | ImporterSettingType::Map { .. }
        | ImporterSettingType::Object { .. } => ("text", Vec::new()),
    }
}

fn humanize(key: &str) -> String {
    key.split('_')
        .filter(|word| !word.is_empty())
        .map(|word| {
            let mut characters = word.chars();
            match characters.next() {
                Some(first) => {
                    let mut title = first.to_uppercase().collect::<String>();
                    title.extend(characters);
                    title
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn json_pointer(path: &[&str]) -> String {
    path.iter()
        .map(|segment| format!("/{}", escape_pointer_segment(segment)))
        .collect()
}

fn escape_pointer_segment(segment: &str) -> String {
    segment.replace('~', "~0").replace('/', "~1")
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use acacia_asset::{
        ImporterSettingField, ImporterSettingType, ImporterSettingValue, ImporterSettings,
        ImporterSettingsSchema,
    };

    use super::{render_import_settings, ResolvedImportSettings};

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
                    ImporterSettingValue::Table(BTreeMap::from([
                        ("enabled".to_string(), ImporterSettingValue::Boolean(true)),
                        (
                            "mode".to_string(),
                            ImporterSettingValue::String("lossless".to_string()),
                        ),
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
                    ImporterSettingValue::Integer(4),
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
                    ImporterSettingValue::Integer(-1),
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
                (
                    "Import",
                    "Compression / Enabled",
                    "/compression/enabled",
                    "bool"
                ),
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
                    ImporterSettingValue::Array(vec![
                        ImporterSettingValue::String("r".to_string()),
                        ImporterSettingValue::String("g".to_string()),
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
                    ImporterSettingValue::Table(BTreeMap::from([(
                        "idle".to_string(),
                        ImporterSettingValue::Float(0.5),
                    )])),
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
            ImporterSettingField::new(
                ImporterSettingType::Boolean,
                ImporterSettingValue::Boolean(true),
            )
            .unwrap(),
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
}
