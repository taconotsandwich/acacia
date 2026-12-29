use alloc::collections::{BTreeMap, BTreeSet};

use acacia_binary::{Table, Value};

use super::{
    DroppedImporterSetting, INITIAL_SETTINGS_VERSION, ImporterSettingField, ImporterSettingType, ImporterSettings,
    ImporterSettingsError, SETTINGS_VERSION_FIELD,
};

pub(super) fn collect_schema_fields<I, K>(
    fields: I,
) -> Result<BTreeMap<String, ImporterSettingField>, ImporterSettingsError>
where
    I: IntoIterator<Item = (K, ImporterSettingField)>,
    K: Into<String>,
{
    let mut ordered = BTreeMap::new();
    for (key, field) in fields {
        let key = key.into();
        if ordered.contains_key(&key) {
            return Err(ImporterSettingsError::DuplicateKey {
                path: "$".to_owned(),
                key,
            });
        }
        validate_schema_key("$", &key)?;
        let path = field_path("$", &key);
        validate_type_schema(&field.setting_type, &path)?;
        validate_value(&field.default, &field.setting_type, &path)?;
        ordered.insert(key, field);
    }
    Ok(ordered)
}

pub(super) fn validate_version_field(
    fields: &BTreeMap<String, ImporterSettingField>,
) -> Result<(), ImporterSettingsError> {
    let Some(field) = fields.get(SETTINGS_VERSION_FIELD) else {
        return Ok(());
    };
    let is_initial_version = matches!(
        (&field.setting_type, &field.default),
        (
            ImporterSettingType::Integer {
                minimum: None,
                maximum: None,
            },
            Value::Integer(INITIAL_SETTINGS_VERSION)
        )
    );
    if is_initial_version {
        Ok(())
    } else {
        Err(ImporterSettingsError::InvalidSchema {
            path: field_path("$", SETTINGS_VERSION_FIELD),
            reason: format!(
                "the reserved settings version must declare initial numeric version {INITIAL_SETTINGS_VERSION}"
            ),
        })
    }
}

pub(super) fn validate_initial_version(settings: &ImporterSettings) -> Result<(), ImporterSettingsError> {
    let path = field_path("$", SETTINGS_VERSION_FIELD);
    let Some(value) = settings.get(SETTINGS_VERSION_FIELD) else {
        return Err(ImporterSettingsError::MissingField { path });
    };
    let Value::Integer(actual) = value else {
        return Err(ImporterSettingsError::TypeMismatch {
            path,
            expected: "an integer",
            actual: value_type_name(value),
        });
    };
    if *actual != INITIAL_SETTINGS_VERSION {
        return Err(ImporterSettingsError::UnsupportedVersion {
            actual: *actual,
            expected: INITIAL_SETTINGS_VERSION,
        });
    }
    Ok(())
}

pub(super) fn canonicalize_value(value: Value, path: &str) -> Result<Value, ImporterSettingsError> {
    match value {
        Value::Float(value) if !value.is_finite() => {
            Err(ImporterSettingsError::NonFiniteFloat { path: path.to_owned() })
        }
        Value::Float(value) => {
            // Canonicalize -0.0 to 0.0; every other finite value passes through.
            let canonical = if value == 0.0 { 0.0 } else { value };
            Ok(Value::Float(canonical))
        }
        Value::Datetime(_) => Err(ImporterSettingsError::DatetimeValue { path: path.to_owned() }),
        Value::Array(values) => values
            .into_iter()
            .enumerate()
            .map(|(index, value)| canonicalize_value(value, &index_path(path, index)))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        Value::Table(values) => {
            let mut canonical = Table::new();
            for (key, value) in values {
                validate_key(path, &key)?;
                canonical.insert(key.clone(), canonicalize_value(value, &field_path(path, &key))?);
            }
            Ok(Value::Table(canonical))
        }
        value => Ok(value),
    }
}

pub(super) fn validate_type_schema(
    setting_type: &ImporterSettingType,
    path: &str,
) -> Result<(), ImporterSettingsError> {
    match setting_type {
        ImporterSettingType::Integer { minimum, maximum } => {
            if matches!((minimum, maximum), (Some(minimum), Some(maximum)) if minimum > maximum) {
                return Err(ImporterSettingsError::InvalidSchema {
                    path: path.to_owned(),
                    reason: "integer minimum exceeds maximum".to_owned(),
                });
            }
        }
        ImporterSettingType::Float { minimum, maximum } => {
            if minimum.is_some_and(|value| !value.is_finite()) || maximum.is_some_and(|value| !value.is_finite()) {
                return Err(ImporterSettingsError::InvalidSchema {
                    path: path.to_owned(),
                    reason: "float bounds must be finite".to_owned(),
                });
            }
            if matches!((minimum, maximum), (Some(minimum), Some(maximum)) if minimum > maximum) {
                return Err(ImporterSettingsError::InvalidSchema {
                    path: path.to_owned(),
                    reason: "float minimum exceeds maximum".to_owned(),
                });
            }
        }
        ImporterSettingType::Choice { values } => {
            if values.is_empty() {
                return Err(ImporterSettingsError::InvalidSchema {
                    path: path.to_owned(),
                    reason: "choice must declare at least one value".to_owned(),
                });
            }
            let unique = values.iter().collect::<BTreeSet<_>>();
            if unique.len() != values.len() {
                return Err(ImporterSettingsError::InvalidSchema {
                    path: path.to_owned(),
                    reason: "choice values must be unique".to_owned(),
                });
            }
        }
        ImporterSettingType::Array { element } => {
            validate_type_schema(element, &index_path(path, 0))?;
        }
        ImporterSettingType::Object { fields } => {
            for (key, setting_type) in fields {
                validate_schema_key(path, key)?;
                validate_type_schema(setting_type, &field_path(path, key))?;
            }
        }
        ImporterSettingType::Map { value } => {
            validate_type_schema(value, &field_path(path, "<key>"))?;
        }
        ImporterSettingType::Optional { value, default } => {
            if matches!(value.as_ref(), ImporterSettingType::Optional { .. }) {
                return Err(ImporterSettingsError::InvalidSchema {
                    path: path.to_owned(),
                    reason: "optional setting types cannot be nested".to_owned(),
                });
            }
            validate_type_schema(value, path)?;
            validate_value(default, value, path)?;
        }
        ImporterSettingType::Boolean | ImporterSettingType::String => {}
    }
    Ok(())
}

pub(super) fn validate_value(
    value: &Value,
    setting_type: &ImporterSettingType,
    path: &str,
) -> Result<(), ImporterSettingsError> {
    match (value, setting_type) {
        (Value::Boolean(_), ImporterSettingType::Boolean) | (Value::String(_), ImporterSettingType::String) => Ok(()),
        (Value::Integer(value), ImporterSettingType::Integer { minimum, maximum }) => {
            if minimum.is_some_and(|minimum| *value < minimum) || maximum.is_some_and(|maximum| *value > maximum) {
                Err(ImporterSettingsError::OutOfRange { path: path.to_owned() })
            } else {
                Ok(())
            }
        }
        (Value::Float(value), ImporterSettingType::Float { minimum, maximum }) => {
            if minimum.is_some_and(|minimum| *value < minimum) || maximum.is_some_and(|maximum| *value > maximum) {
                Err(ImporterSettingsError::OutOfRange { path: path.to_owned() })
            } else {
                Ok(())
            }
        }
        (Value::String(value), ImporterSettingType::Choice { values }) => {
            if values.contains(value) {
                Ok(())
            } else {
                Err(ImporterSettingsError::InvalidChoice {
                    path: path.to_owned(),
                    value: value.clone(),
                })
            }
        }
        (Value::Array(values), ImporterSettingType::Array { element }) => values
            .iter()
            .enumerate()
            .try_for_each(|(index, value)| validate_value(value, element, &index_path(path, index))),
        (Value::Table(values), ImporterSettingType::Object { fields }) => validate_object(values, fields, path),
        (Value::Table(values), ImporterSettingType::Map { value }) => {
            for (key, item) in values {
                validate_value(item, value, &field_path(path, key))?;
            }
            Ok(())
        }
        (
            value,
            ImporterSettingType::Optional {
                value: setting_type, ..
            },
        ) => validate_value(value, setting_type, path),
        (value, setting_type) => Err(ImporterSettingsError::TypeMismatch {
            path: path.to_owned(),
            expected: setting_type_name(setting_type),
            actual: value_type_name(value),
        }),
    }
}

pub(super) fn materialize_value(
    value: &Value,
    setting_type: &ImporterSettingType,
    path: &str,
) -> Result<Value, ImporterSettingsError> {
    match (value, setting_type) {
        (Value::Array(values), ImporterSettingType::Array { element }) => values
            .iter()
            .enumerate()
            .map(|(index, value)| materialize_value(value, element, &index_path(path, index)))
            .collect::<Result<Vec<_>, _>>()
            .map(Value::Array),
        (Value::Table(values), ImporterSettingType::Object { fields }) => {
            materialize_object(values, fields, path).map(Value::Table)
        }
        (Value::Table(values), ImporterSettingType::Map { value: item_type }) => values
            .iter()
            .map(|(key, value)| {
                Ok((
                    key.clone(),
                    materialize_value(value, item_type, &field_path(path, key))?,
                ))
            })
            .collect::<Result<Table, _>>()
            .map(Value::Table),
        (
            value,
            ImporterSettingType::Optional {
                value: setting_type, ..
            },
        ) => materialize_value(value, setting_type, path),
        (value, setting_type) => {
            validate_value(value, setting_type, path)?;
            Ok(value.clone())
        }
    }
}

fn materialize_object(
    values: &BTreeMap<String, Value>,
    fields: &BTreeMap<String, ImporterSettingType>,
    path: &str,
) -> Result<Table, ImporterSettingsError> {
    for key in values.keys() {
        if !fields.contains_key(key) {
            return Err(ImporterSettingsError::UnknownField {
                path: field_path(path, key),
            });
        }
    }

    let mut materialized = Table::new();
    for (key, setting_type) in fields {
        let field_path = field_path(path, key);
        let value = match values.get(key) {
            Some(value) => materialize_value(value, setting_type, &field_path)?,
            None => {
                let default = setting_type
                    .optional_default()
                    .ok_or_else(|| ImporterSettingsError::MissingField {
                        path: field_path.clone(),
                    })?;
                materialize_value(default, setting_type, &field_path)?
            }
        };
        materialized.insert(key.clone(), value);
    }
    Ok(materialized)
}

pub(super) fn reconcile_value(
    value: &Value,
    setting_type: &ImporterSettingType,
    default: &Value,
    path: &str,
    dropped: &mut Vec<DroppedImporterSetting>,
) -> Value {
    if let ImporterSettingType::Optional { value: inner, .. } = setting_type {
        return reconcile_value(value, inner, default, path, dropped);
    }
    if let (ImporterSettingType::Object { fields }, Value::Table(stored), Value::Table(defaults)) =
        (setting_type, value, default)
    {
        return Value::Table(reconcile_object(stored, fields, defaults, path, dropped));
    }
    let schema_path = format!("$.{path}");
    match materialize_value(value, setting_type, &schema_path) {
        Ok(valid) => valid,
        Err(error) => {
            dropped.push(DroppedImporterSetting {
                field: path.to_owned(),
                reason: error.to_string(),
            });
            default.clone()
        }
    }
}

fn reconcile_object(
    stored: &BTreeMap<String, Value>,
    fields: &BTreeMap<String, ImporterSettingType>,
    defaults: &BTreeMap<String, Value>,
    path: &str,
    dropped: &mut Vec<DroppedImporterSetting>,
) -> Table {
    for key in stored.keys() {
        if !fields.contains_key(key) {
            dropped.push(DroppedImporterSetting {
                field: field_path(path, key),
                reason: "field is no longer declared".to_owned(),
            });
        }
    }
    let mut reconciled = Table::new();
    for (key, field_type) in fields {
        let child_path = field_path(path, key);
        let child_default = defaults
            .get(key)
            .or_else(|| field_type.optional_default())
            .expect("validated object default must provide every required field");
        let value = match stored.get(key) {
            Some(child_stored) => reconcile_value(child_stored, field_type, child_default, &child_path, dropped),
            None => child_default.clone(),
        };
        reconciled.insert(key.clone(), value);
    }
    reconciled
}

fn validate_object(
    values: &BTreeMap<String, Value>,
    fields: &BTreeMap<String, ImporterSettingType>,
    path: &str,
) -> Result<(), ImporterSettingsError> {
    for key in values.keys() {
        if !fields.contains_key(key) {
            return Err(ImporterSettingsError::UnknownField {
                path: field_path(path, key),
            });
        }
    }
    for (key, setting_type) in fields {
        let field_path = field_path(path, key);
        let Some(value) = values.get(key) else {
            if setting_type.optional_default().is_some() {
                continue;
            }
            return Err(ImporterSettingsError::MissingField { path: field_path });
        };
        validate_value(value, setting_type, &field_path)?;
    }
    Ok(())
}

pub(super) fn validate_key(path: &str, key: &str) -> Result<(), ImporterSettingsError> {
    let valid = !key.is_empty() && key.trim() == key && !key.chars().any(char::is_control);
    if valid {
        Ok(())
    } else {
        Err(ImporterSettingsError::InvalidKey {
            path: path.to_owned(),
            key: key.to_owned(),
        })
    }
}

fn validate_schema_key(path: &str, key: &str) -> Result<(), ImporterSettingsError> {
    let mut bytes = key.bytes();
    let valid = bytes.next().is_some_and(|byte| byte.is_ascii_lowercase())
        && bytes.all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_');
    if valid {
        Ok(())
    } else {
        Err(ImporterSettingsError::InvalidKey {
            path: path.to_owned(),
            key: key.to_owned(),
        })
    }
}

fn setting_type_name(setting_type: &ImporterSettingType) -> &'static str {
    match setting_type {
        ImporterSettingType::Boolean => "a boolean",
        ImporterSettingType::Integer { .. } => "an integer",
        ImporterSettingType::Float { .. } => "a float",
        ImporterSettingType::String => "a string",
        ImporterSettingType::Choice { .. } => "a declared choice",
        ImporterSettingType::Array { .. } => "an array",
        ImporterSettingType::Object { .. } => "an object",
        ImporterSettingType::Map { .. } => "a string-keyed map",
        ImporterSettingType::Optional { value, .. } => setting_type_name(value),
    }
}

pub(super) fn value_type_name(value: &Value) -> &'static str {
    match value {
        Value::String(_) => "a string",
        Value::Integer(_) => "an integer",
        Value::Float(_) => "a float",
        Value::Boolean(_) => "a boolean",
        Value::Datetime(_) => "a datetime",
        Value::Array(_) => "an array",
        Value::Table(_) => "an object",
    }
}

pub(super) fn field_path(parent: &str, key: &str) -> String {
    format!("{parent}.{key}")
}

fn index_path(parent: &str, index: usize) -> String {
    format!("{parent}[{index}]")
}
