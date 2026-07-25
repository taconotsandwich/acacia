use acacia_asset::{
    ImporterSettingField, ImporterSettingType, ImporterSettingValue, ImporterSettingsSchema,
};

pub(super) fn parse_json_pointer(pointer: &str) -> Result<Vec<String>, String> {
    if pointer.is_empty() {
        return Err("the root importer settings object is not editable".to_string());
    }
    let Some(encoded_segments) = pointer.strip_prefix('/') else {
        return Err(format!(
            "importer setting key '{pointer}' is not a JSON Pointer"
        ));
    };

    encoded_segments
        .split('/')
        .map(|segment| decode_pointer_segment(pointer, segment))
        .collect()
}

pub(super) fn setting_type_at_pointer<'a>(
    schema: &'a ImporterSettingsSchema,
    pointer: &str,
) -> Result<&'a ImporterSettingType, String> {
    let segments = parse_json_pointer(pointer)?;
    let (first, nested) = segments
        .split_first()
        .expect("a non-root JSON Pointer contains at least one segment");
    let mut setting_type = schema
        .fields()
        .get(first)
        .map(ImporterSettingField::setting_type)
        .ok_or_else(|| format!("unknown importer setting pointer '{pointer}'"))?;

    for segment in nested {
        let ImporterSettingType::Object { fields } = setting_type else {
            return Err(format!(
                "importer setting pointer '{pointer}' traverses a non-object setting"
            ));
        };
        setting_type = fields
            .get(segment)
            .ok_or_else(|| format!("unknown importer setting pointer '{pointer}'"))?;
    }
    Ok(setting_type)
}

pub(super) fn parse_editor_value(
    setting_type: &ImporterSettingType,
    raw: &str,
) -> Result<ImporterSettingValue, String> {
    let value = match setting_type {
        ImporterSettingType::Boolean => match raw {
            "true" => ImporterSettingValue::Boolean(true),
            "false" => ImporterSettingValue::Boolean(false),
            _ => return Err("expected 'true' or 'false'".to_string()),
        },
        ImporterSettingType::Integer { .. } => {
            ImporterSettingValue::Integer(raw.parse::<i64>().map_err(|error| error.to_string())?)
        }
        ImporterSettingType::Float { .. } => {
            let value = raw.parse::<f64>().map_err(|error| error.to_string())?;
            if !value.is_finite() {
                return Err("expected a finite float".to_string());
            }
            ImporterSettingValue::Float(value)
        }
        ImporterSettingType::String | ImporterSettingType::Choice { .. } => {
            ImporterSettingValue::String(raw.to_string())
        }
        ImporterSettingType::Array { .. } => {
            let value = serde_json::from_str::<ImporterSettingValue>(raw)
                .map_err(|error| format!("expected strict JSON array: {error}"))?;
            if !matches!(value, ImporterSettingValue::Array(_)) {
                return Err("expected strict JSON array".to_string());
            }
            value
        }
        ImporterSettingType::Map { .. } => {
            let value = serde_json::from_str::<ImporterSettingValue>(raw)
                .map_err(|error| format!("expected strict JSON object: {error}"))?;
            if !matches!(value, ImporterSettingValue::Table(_)) {
                return Err("expected strict JSON object".to_string());
            }
            value
        }
        ImporterSettingType::Object { .. } => {
            return Err("object settings are edited through their leaf fields".to_string());
        }
    };

    ImporterSettingField::new(setting_type.clone(), value.clone())
        .map_err(|error| error.to_string())?;
    Ok(value)
}

pub(super) fn format_editor_value(
    setting_type: &ImporterSettingType,
    value: &ImporterSettingValue,
) -> Result<String, String> {
    match (setting_type, value) {
        (ImporterSettingType::Boolean, ImporterSettingValue::Boolean(value)) => {
            Ok(value.to_string())
        }
        (ImporterSettingType::Integer { .. }, ImporterSettingValue::Integer(value)) => {
            Ok(value.to_string())
        }
        (ImporterSettingType::Float { .. }, ImporterSettingValue::Float(value)) => {
            Ok(value.to_string())
        }
        (
            ImporterSettingType::String | ImporterSettingType::Choice { .. },
            ImporterSettingValue::String(value),
        ) => Ok(value.clone()),
        (ImporterSettingType::Array { .. }, ImporterSettingValue::Array(_))
        | (ImporterSettingType::Map { .. }, ImporterSettingValue::Table(_)) => {
            serde_json::to_string(value).map_err(|error| error.to_string())
        }
        (ImporterSettingType::Object { .. }, ImporterSettingValue::Table(_)) => {
            Err("object settings are rendered through their leaf fields".to_string())
        }
        _ => Err("importer setting value does not match its catalog schema".to_string()),
    }
}

fn decode_pointer_segment(pointer: &str, encoded: &str) -> Result<String, String> {
    let mut decoded = String::with_capacity(encoded.len());
    let mut characters = encoded.chars();
    while let Some(character) = characters.next() {
        if character != '~' {
            decoded.push(character);
            continue;
        }
        match characters.next() {
            Some('0') => decoded.push('~'),
            Some('1') => decoded.push('/'),
            _ => {
                return Err(format!(
                    "importer setting key '{pointer}' has an invalid JSON Pointer escape"
                ));
            }
        }
    }
    Ok(decoded)
}

#[cfg(test)]
mod tests {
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
    }
}
