use alloc::collections::BTreeMap;

use acacia_binary::{Table, Value};

use self::validation::{
    canonicalize_value, collect_schema_fields, field_path, materialize_value, reconcile_value,
    validate_initial_version, validate_key, validate_type_schema, validate_value, validate_version_field,
    value_type_name,
};

mod validation;

const SETTINGS_VERSION_FIELD: &str = "settings_version";
/// The stored schema version of a versioned importer settings table.
pub const INITIAL_SETTINGS_VERSION: i64 = 0;

#[derive(Clone, Debug, PartialEq)]
pub struct ImporterSettings {
    values: Table,
}

impl Eq for ImporterSettings {}

impl ImporterSettings {
    #[must_use]
    pub fn empty() -> Self {
        Self { values: Table::new() }
    }

    pub fn new<I, K>(values: I) -> Result<Self, ImporterSettingsError>
    where
        I: IntoIterator<Item = (K, Value)>,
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
            canonical.insert(key.clone(), canonicalize_value(value, &field_path("$", &key))?);
        }
        Ok(Self { values: canonical })
    }

    #[must_use]
    pub fn values(&self) -> &BTreeMap<String, Value> {
        &self.values
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.get(key)
    }

    #[must_use]
    pub fn canonical_bytes(&self) -> Vec<u8> {
        serde_json::to_vec(&self.values).expect("validated importer settings must have a JSON encoding")
    }
}

impl TryFrom<Value> for ImporterSettings {
    type Error = ImporterSettingsError;

    fn try_from(value: Value) -> Result<Self, ImporterSettingsError> {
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
        default: Value,
    },
}

impl ImporterSettingType {
    /// Builds a [`ImporterSettingType::Choice`] variant from static option labels.
    #[must_use]
    pub fn choice(values: &[&str]) -> Self {
        Self::Choice {
            values: values.iter().map(|value| (*value).to_owned()).collect(),
        }
    }

    #[must_use]
    pub fn optional_default(&self) -> Option<&Value> {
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
    default: Value,
    label: Option<String>,
    tooltip: Option<String>,
    hidden: bool,
}

impl ImporterSettingField {
    pub fn new(setting_type: ImporterSettingType, default: Value) -> Result<Self, ImporterSettingsError> {
        validate_type_schema(&setting_type, "$")?;
        let default = canonicalize_value(default, "$")?;
        validate_value(&default, &setting_type, "$")?;
        Ok(Self {
            setting_type,
            default,
            label: None,
            tooltip: None,
            hidden: false,
        })
    }

    /// Builds a boolean importer setting field.
    #[must_use]
    pub fn boolean(default: bool) -> Self {
        Self {
            setting_type: ImporterSettingType::Boolean,
            default: Value::Boolean(default),
            label: None,
            tooltip: None,
            hidden: false,
        }
    }

    /// Wraps an existing setting field as optional with the inner default.
    #[must_use]
    pub fn optional(inner: Self) -> Self {
        let mut field = Self::new(
            ImporterSettingType::Optional {
                value: alloc::boxed::Box::new(inner.setting_type),
                default: inner.default.clone(),
            },
            inner.default,
        )
        .expect("optional setting wrapping a valid field must be valid");
        field.label = inner.label;
        field.tooltip = inner.tooltip;
        field.hidden = inner.hidden;
        field
    }

    /// Builds an integer importer setting field with optional bounds.
    pub fn integer(default: i64, minimum: Option<i64>, maximum: Option<i64>) -> Result<Self, ImporterSettingsError> {
        Self::new(
            ImporterSettingType::Integer { minimum, maximum },
            Value::Integer(default),
        )
    }

    /// Builds a float importer setting field with optional bounds.
    pub fn float(default: f64, minimum: Option<f64>, maximum: Option<f64>) -> Result<Self, ImporterSettingsError> {
        Self::new(ImporterSettingType::Float { minimum, maximum }, Value::Float(default))
    }

    /// Builds a choice importer setting field from static option labels.
    pub fn choice(default: impl Into<String>, values: &[&str]) -> Result<Self, ImporterSettingsError> {
        Self::new(ImporterSettingType::choice(values), Value::String(default.into()))
    }

    /// Sets an explicit inspector display label (replaces humanized key).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        let label = label.into();
        self.label = (!label.trim().is_empty()).then_some(label);
        self
    }

    /// Sets an inspector tooltip shown for this setting field.
    #[must_use]
    pub fn with_tooltip(mut self, tooltip: impl Into<String>) -> Self {
        let tooltip = tooltip.into();
        self.tooltip = (!tooltip.trim().is_empty()).then_some(tooltip);
        self
    }

    /// Marks whether this setting field is hidden from the inspector.
    #[must_use]
    pub fn with_hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }

    #[must_use]
    pub fn setting_type(&self) -> &ImporterSettingType {
        &self.setting_type
    }

    #[must_use]
    pub fn default_value(&self) -> &Value {
        &self.default
    }

    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }

    #[must_use]
    pub fn tooltip(&self) -> Option<&str> {
        self.tooltip.as_deref()
    }

    #[must_use]
    pub fn is_hidden(&self) -> bool {
        self.hidden
    }
}

/// One stored setting field dropped while reconciling a managed importer's
/// stored settings against its current schema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DroppedImporterSetting {
    pub field: String,
    pub reason: String,
}

/// Canonical settings produced by reconciling a managed importer's stored
/// values against its current schema, alongside any dropped fields.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReconciledImporterSettings {
    pub settings: ImporterSettings,
    pub dropped: Vec<DroppedImporterSetting>,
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
    /// editor controls.
    pub fn new_versioned<I, K>(fields: I) -> Result<Self, ImporterSettingsError>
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
                    let default = field
                        .setting_type
                        .optional_default()
                        .ok_or_else(|| ImporterSettingsError::MissingField { path: path.clone() })?;
                    materialize_value(default, &field.setting_type, &path)?
                }
            };
            values.insert(key.clone(), value);
        }

        let materialized = ImporterSettings::new(values)?;
        self.validate(&materialized)?;
        Ok(materialized)
    }

    /// Reconcile stored settings for a managed importer against its current
    /// schema: missing fields take their default, and stored values whose field
    /// is gone or no longer fits are dropped in favor of the default and
    /// reported in `dropped`.
    #[must_use]
    pub fn reconcile_managed_settings(&self, settings: &ImporterSettings) -> ReconciledImporterSettings {
        let mut dropped = Vec::new();
        for key in settings.values().keys() {
            if !self.fields.contains_key(key) {
                dropped.push(DroppedImporterSetting {
                    field: key.clone(),
                    reason: "field is no longer declared".to_owned(),
                });
            }
        }

        let mut values = Table::new();
        for (key, field) in &self.fields {
            let value = match settings.values().get(key) {
                Some(stored) => reconcile_value(stored, &field.setting_type, &field.default, key, &mut dropped),
                None => field.default.clone(),
            };
            values.insert(key.clone(), value);
        }

        let reconciled = ImporterSettings::new(values)
            .expect("reconciled managed importer settings must satisfy the validated schema");
        debug_assert!(self.validate(&reconciled).is_ok());
        ReconciledImporterSettings {
            settings: reconciled,
            dropped,
        }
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
    #[error("importer settings: unsupported version {actual}; expected {expected}")]
    UnsupportedVersion { actual: i64, expected: i64 },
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

mod serde_impl;
#[cfg(test)]
#[path = "tests/importer_settings/mod.rs"]
mod tests;
