use alloc::collections::{BTreeMap, BTreeSet};

pub use acacia_binary::Value as ImporterSettingValue;
use acacia_binary::{Table, Value};

const SETTINGS_VERSION_FIELD: &str = "settings_version";
const INITIAL_SETTINGS_VERSION: i64 = 1;

#[derive(Clone, Debug, PartialEq)]
pub struct ImporterSettings {
    values: Table,
}

impl Eq for ImporterSettings {}

impl ImporterSettings {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            values: Table::new(),
        }
    }

    pub fn new<I, K>(values: I) -> Result<Self, ImporterSettingsError>
    where
        I: IntoIterator<Item = (K, ImporterSettingValue)>,
        K: Into<String>,
    {
        let mut canonical = Table::new();
        for (key, value) in values {
            let key = key.into();
            if canonical.contains_key(&key) {
                return Err(ImporterSettingsError::DuplicateKey {
                    path: "$".to_owned(),
                    key,
                });
            }
            validate_key("$", &key)?;
            canonical.insert(
                key.clone(),
                canonicalize_value(value, &field_path("$", &key))?,
            );
        }
        Ok(Self { values: canonical })
    }

    #[must_use]
    pub fn values(&self) -> &BTreeMap<String, ImporterSettingValue> {
        &self.values
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&ImporterSettingValue> {
        self.values.get(key)
    }

    #[must_use]
    pub fn canonical_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(&self.values)
            .expect("validated importer settings must have a JSON encoding")
    }
}

impl TryFrom<Value> for ImporterSettings {
    type Error = ImporterSettingsError;

    fn try_from(value: Value) -> Result<Self, Self::Error> {
        match value {
            Value::Table(values) => Self::new(values),
            value => Err(ImporterSettingsError::RootMustBeObject {
                actual: value_type_name(&value),
            }),
        }
    }
}

impl From<ImporterSettings> for Value {
    fn from(settings: ImporterSettings) -> Self {
        Self::Table(settings.values)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ImporterSettingType {
    Boolean,
    Integer {
        minimum: Option<i64>,
        maximum: Option<i64>,
    },
    Float {
        minimum: Option<f64>,
        maximum: Option<f64>,
    },
    String,
    Choice {
        values: Vec<String>,
    },
    Array {
        element: Box<ImporterSettingType>,
    },
    Object {
        fields: BTreeMap<String, ImporterSettingType>,
    },
    Map {
        value: Box<ImporterSettingType>,
    },
    Optional {
        value: Box<ImporterSettingType>,
        default: ImporterSettingValue,
    },
}

impl ImporterSettingType {
    #[must_use]
    pub fn optional_default(&self) -> Option<&ImporterSettingValue> {
        match self {
            Self::Optional { default, .. } => Some(default),
            _ => None,
        }
    }

    #[must_use]
    pub fn value_type(&self) -> &Self {
        match self {
            Self::Optional { value, .. } => value.value_type(),
            _ => self,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImporterSettingField {
    setting_type: ImporterSettingType,
    default: ImporterSettingValue,
}

impl ImporterSettingField {
    pub fn new(
        setting_type: ImporterSettingType,
        default: ImporterSettingValue,
    ) -> Result<Self, ImporterSettingsError> {
        validate_type_schema(&setting_type, "$")?;
        let default = canonicalize_value(default, "$")?;
        validate_value(&default, &setting_type, "$")?;
        Ok(Self {
            setting_type,
            default,
        })
    }

    #[must_use]
    pub fn setting_type(&self) -> &ImporterSettingType {
        &self.setting_type
    }

    #[must_use]
    pub fn default_value(&self) -> &ImporterSettingValue {
        &self.default
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImporterSettingsSchema {
    fields: BTreeMap<String, ImporterSettingField>,
}

impl ImporterSettingsSchema {
    #[must_use]
    pub fn empty() -> Self {
        Self {
            fields: BTreeMap::new(),
        }
    }

    pub fn new<I, K>(fields: I) -> Result<Self, ImporterSettingsError>
    where
        I: IntoIterator<Item = (K, ImporterSettingField)>,
        K: Into<String>,
    {
        let ordered = collect_schema_fields(fields)?;
        validate_version_field(&ordered)?;
        Ok(Self { fields: ordered })
    }

    /// Create the first version of a persisted importer-settings contract.
    ///
    /// The reserved version is stored in every settings value but omitted from
    /// editor controls. No unversioned or v0 settings contract is implied.
    pub fn new_versioned_v1<I, K>(fields: I) -> Result<Self, ImporterSettingsError>
    where
        I: IntoIterator<Item = (K, ImporterSettingField)>,
        K: Into<String>,
    {
        let mut ordered = collect_schema_fields(fields)?;
        if ordered.contains_key(SETTINGS_VERSION_FIELD) {
            return Err(ImporterSettingsError::DuplicateKey {
                path: "$".to_owned(),
                key: SETTINGS_VERSION_FIELD.to_owned(),
            });
        }
        ordered.insert(
            SETTINGS_VERSION_FIELD.to_owned(),
            ImporterSettingField::new(
                ImporterSettingType::Integer {
                    minimum: None,
                    maximum: None,
                },
                Value::Integer(INITIAL_SETTINGS_VERSION),
            )?,
        );
        Ok(Self { fields: ordered })
    }

    #[must_use]
    pub fn fields(&self) -> &BTreeMap<String, ImporterSettingField> {
        &self.fields
    }

    pub fn editable_fields(&self) -> impl Iterator<Item = (&String, &ImporterSettingField)> {
        self.fields
            .iter()
            .filter(|(key, _)| key.as_str() != SETTINGS_VERSION_FIELD)
    }

    #[must_use]
    pub fn defaults(&self) -> ImporterSettings {
        ImporterSettings::new(
            self.fields
                .iter()
                .map(|(key, field)| (key.clone(), field.default.clone())),
        )
        .expect("validated importer settings schema must produce canonical defaults")
    }

    pub fn validate(&self, settings: &ImporterSettings) -> Result<(), ImporterSettingsError> {
        if self.fields.contains_key(SETTINGS_VERSION_FIELD) {
            validate_initial_version(settings)?;
        }
        for key in settings.values().keys() {
            if !self.fields.contains_key(key) {
                return Err(ImporterSettingsError::UnknownField {
                    path: field_path("$", key),
                });
            }
        }
        for (key, field) in &self.fields {
            let path = field_path("$", key);
            let Some(value) = settings.values().get(key) else {
                if field.setting_type.optional_default().is_some() {
                    continue;
                }
                return Err(ImporterSettingsError::MissingField { path });
            };
            validate_value(value, &field.setting_type, &path)?;
        }
        Ok(())
    }

    /// Return the complete canonical settings represented by `settings`.
    ///
    /// Only fields explicitly declared [`ImporterSettingType::Optional`] may
    /// be absent. Their declared defaults are inserted recursively through
    /// objects, maps, and arrays before the result is validated.
    pub fn materialize_optional_defaults(
        &self,
        settings: &ImporterSettings,
    ) -> Result<ImporterSettings, ImporterSettingsError> {
        for key in settings.values().keys() {
            if !self.fields.contains_key(key) {
                return Err(ImporterSettingsError::UnknownField {
                    path: field_path("$", key),
                });
            }
        }

        let mut values = Table::new();
        for (key, field) in &self.fields {
            let path = field_path("$", key);
            let value = match settings.values().get(key) {
                Some(value) => materialize_value(value, &field.setting_type, &path)?,
                None => {
                    let default = field.setting_type.optional_default().ok_or_else(|| {
                        ImporterSettingsError::MissingField { path: path.clone() }
                    })?;
                    materialize_value(default, &field.setting_type, &path)?
                }
            };
            values.insert(key.clone(), value);
        }

        let materialized = ImporterSettings::new(values)?;
        self.validate(&materialized)?;
        Ok(materialized)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ImporterSettingsError {
    #[error("importer settings root must be an object, got {actual}")]
    RootMustBeObject { actual: &'static str },
    #[error("duplicate importer setting key '{key}' in {path}")]
    DuplicateKey { path: String, key: String },
    #[error("invalid importer setting key '{key}' in {path}")]
    InvalidKey { path: String, key: String },
    #[error("importer setting {path} cannot contain a datetime value")]
    DatetimeValue { path: String },
    #[error("importer setting {path} cannot contain a non-finite float")]
    NonFiniteFloat { path: String },
    #[error("invalid importer settings schema at {path}: {reason}")]
    InvalidSchema { path: String, reason: String },
    #[error("missing importer setting {path}")]
    MissingField { path: String },
    #[error(
        "importer settings are unversioned; expected version 1; v1 is the first version and has no predecessor to migrate"
    )]
    MissingInitialVersion,
    #[error("importer settings version {actual} is newer than supported version {expected}")]
    NewerVersion { actual: i64, expected: i64 },
    #[error(
        "importer settings version {actual} is unsupported; expected version {expected}; v1 is the first version and has no predecessor to migrate"
    )]
    UnsupportedInitialVersion { actual: i64, expected: i64 },
    #[error("unknown importer setting {path}")]
    UnknownField { path: String },
    #[error("importer setting {path} must be {expected}, got {actual}")]
    TypeMismatch {
        path: String,
        expected: &'static str,
        actual: &'static str,
    },
    #[error("importer setting {path} is outside the allowed range")]
    OutOfRange { path: String },
    #[error("importer setting {path} has unsupported choice '{value}'")]
    InvalidChoice { path: String, value: String },
}

fn collect_schema_fields<I, K>(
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

fn validate_version_field(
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
            reason: "the reserved settings version must declare initial numeric version 1"
                .to_owned(),
        })
    }
}

fn validate_initial_version(settings: &ImporterSettings) -> Result<(), ImporterSettingsError> {
    let Some(value) = settings.get(SETTINGS_VERSION_FIELD) else {
        return Err(ImporterSettingsError::MissingInitialVersion);
    };
    let Value::Integer(actual) = value else {
        return Err(ImporterSettingsError::TypeMismatch {
            path: field_path("$", SETTINGS_VERSION_FIELD),
            expected: "an integer",
            actual: value_type_name(value),
        });
    };
    if *actual == INITIAL_SETTINGS_VERSION {
        return Ok(());
    }
    if *actual > INITIAL_SETTINGS_VERSION {
        return Err(ImporterSettingsError::NewerVersion {
            actual: *actual,
            expected: INITIAL_SETTINGS_VERSION,
        });
    }
    Err(ImporterSettingsError::UnsupportedInitialVersion {
        actual: *actual,
        expected: INITIAL_SETTINGS_VERSION,
    })
}

fn canonicalize_value(
    value: ImporterSettingValue,
    path: &str,
) -> Result<ImporterSettingValue, ImporterSettingsError> {
    match value {
        Value::Float(value) if !value.is_finite() => Err(ImporterSettingsError::NonFiniteFloat {
            path: path.to_owned(),
        }),
        Value::Float(value) => {
            // Canonicalize -0.0 to 0.0; every other finite value passes through.
            let canonical = if value == 0.0 { 0.0 } else { value };
            Ok(Value::Float(canonical))
        }
        Value::Datetime(_) => Err(ImporterSettingsError::DatetimeValue {
            path: path.to_owned(),
        }),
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
                canonical.insert(
                    key.clone(),
                    canonicalize_value(value, &field_path(path, &key))?,
                );
            }
            Ok(Value::Table(canonical))
        }
        value => Ok(value),
    }
}

fn validate_type_schema(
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
            if minimum.is_some_and(|value| !value.is_finite())
                || maximum.is_some_and(|value| !value.is_finite())
            {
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

fn validate_value(
    value: &ImporterSettingValue,
    setting_type: &ImporterSettingType,
    path: &str,
) -> Result<(), ImporterSettingsError> {
    match (value, setting_type) {
        (Value::Boolean(_), ImporterSettingType::Boolean)
        | (Value::String(_), ImporterSettingType::String) => Ok(()),
        (Value::Integer(value), ImporterSettingType::Integer { minimum, maximum }) => {
            if minimum.is_some_and(|minimum| *value < minimum)
                || maximum.is_some_and(|maximum| *value > maximum)
            {
                Err(ImporterSettingsError::OutOfRange {
                    path: path.to_owned(),
                })
            } else {
                Ok(())
            }
        }
        (Value::Float(value), ImporterSettingType::Float { minimum, maximum }) => {
            if minimum.is_some_and(|minimum| *value < minimum)
                || maximum.is_some_and(|maximum| *value > maximum)
            {
                Err(ImporterSettingsError::OutOfRange {
                    path: path.to_owned(),
                })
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
        (Value::Array(values), ImporterSettingType::Array { element }) => {
            values.iter().enumerate().try_for_each(|(index, value)| {
                validate_value(value, element, &index_path(path, index))
            })
        }
        (Value::Table(values), ImporterSettingType::Object { fields }) => {
            validate_object(values, fields, path)
        }
        (Value::Table(values), ImporterSettingType::Map { value }) => {
            for (key, item) in values {
                validate_value(item, value, &field_path(path, key))?;
            }
            Ok(())
        }
        (
            value,
            ImporterSettingType::Optional {
                value: setting_type,
                ..
            },
        ) => validate_value(value, setting_type, path),
        (value, setting_type) => Err(ImporterSettingsError::TypeMismatch {
            path: path.to_owned(),
            expected: setting_type_name(setting_type),
            actual: value_type_name(value),
        }),
    }
}

fn materialize_value(
    value: &ImporterSettingValue,
    setting_type: &ImporterSettingType,
    path: &str,
) -> Result<ImporterSettingValue, ImporterSettingsError> {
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
                value: setting_type,
                ..
            },
        ) => materialize_value(value, setting_type, path),
        (value, setting_type) => {
            validate_value(value, setting_type, path)?;
            Ok(value.clone())
        }
    }
}

fn materialize_object(
    values: &BTreeMap<String, ImporterSettingValue>,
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
                let default = setting_type.optional_default().ok_or_else(|| {
                    ImporterSettingsError::MissingField {
                        path: field_path.clone(),
                    }
                })?;
                materialize_value(default, setting_type, &field_path)?
            }
        };
        materialized.insert(key.clone(), value);
    }
    Ok(materialized)
}

fn validate_object(
    values: &BTreeMap<String, ImporterSettingValue>,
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

fn validate_key(path: &str, key: &str) -> Result<(), ImporterSettingsError> {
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

fn value_type_name(value: &ImporterSettingValue) -> &'static str {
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

fn field_path(parent: &str, key: &str) -> String {
    format!("{parent}.{key}")
}

fn index_path(parent: &str, index: usize) -> String {
    format!("{parent}[{index}]")
}

mod serde_impl;
#[cfg(test)]
#[path = "tests/importer_settings/mod.rs"]
mod tests;
