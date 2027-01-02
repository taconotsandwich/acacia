use alloc::collections::BTreeSet;
use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

use super::error::{SettingError, SettingErrorCode};
use super::value::{SettingBlend, SettingValue, SettingValueKind};

/// An inclusive numeric range; an absent bound is open.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SettingRange {
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl SettingRange {
    pub fn new(min: Option<f64>, max: Option<f64>) -> Result<Self, SettingError> {
        let value = Self { min, max };
        value.validate()?;
        Ok(value)
    }

    fn validate(&self) -> Result<(), SettingError> {
        if self.min.is_some_and(|v| !v.is_finite())
            || self.max.is_some_and(|v| !v.is_finite())
            || matches!((self.min, self.max), (Some(a), Some(b)) if a > b)
        {
            return Err(SettingError::new(
                SettingErrorCode::InvalidSchema,
                "invalid inclusive field range",
            ));
        }
        Ok(())
    }
}

/// One named member of an enum field's domain.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingEnumValue {
    pub name: String,
    pub value: i32,
}

impl SettingEnumValue {
    pub fn new(name: impl Into<String>, value: i32) -> Self {
        Self {
            name: name.into(),
            value,
        }
    }
}

fn is_canonical_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// One setting of a schema: its name, kind, default and rules.
///
/// `former_names` are the names the field had before a rename. Saved data
/// that still uses one reads as this field; data is always written under
/// `name`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[non_exhaustive]
pub struct SettingField {
    pub name: String,
    pub value_kind: SettingValueKind,
    pub default_value: SettingValue,
    pub blend: SettingBlend,
    pub label: String,
    pub units: String,
    pub range: Option<SettingRange>,
    pub enum_values: Vec<SettingEnumValue>,
    pub asset_type: Option<String>,
    pub name_scope: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub former_names: Vec<String>,
}

impl SettingField {
    /// The setting called `name`, which holds `default_value` and values of
    /// its kind. [`SettingSchema::new`] checks it with the rest of its schema.
    pub fn new(name: impl Into<String>, default_value: impl Into<SettingValue>) -> Self {
        let default_value = default_value.into();
        Self {
            name: name.into(),
            value_kind: default_value.kind(),
            default_value,
            blend: SettingBlend::Step,
            label: String::new(),
            units: String::new(),
            range: None,
            enum_values: Vec::new(),
            asset_type: None,
            name_scope: None,
            former_names: Vec::new(),
        }
    }

    /// How an override moves the setting; [`SettingBlend::Step`] when not given.
    #[must_use]
    pub fn with_blend(mut self, blend: SettingBlend) -> Self {
        self.blend = blend;
        self
    }

    /// The name an editor shows.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// The unit an editor shows beside the value.
    #[must_use]
    pub fn with_units(mut self, units: impl Into<String>) -> Self {
        self.units = units.into();
        self
    }

    /// The values a numeric setting takes.
    #[must_use]
    pub fn with_range(mut self, range: SettingRange) -> Self {
        self.range = Some(range);
        self
    }

    /// The domain of an `Enum` setting.
    #[must_use]
    pub fn with_enum_values(mut self, enum_values: Vec<SettingEnumValue>) -> Self {
        self.enum_values = enum_values;
        self
    }

    /// The asset type an `AssetReference` setting names.
    #[must_use]
    pub fn with_asset_type(mut self, asset_type: impl Into<String>) -> Self {
        self.asset_type = Some(asset_type.into());
        self
    }

    /// The scope a `NameReference` setting names a member of.
    #[must_use]
    pub fn with_name_scope(mut self, name_scope: impl Into<String>) -> Self {
        self.name_scope = Some(name_scope.into());
        self
    }

    /// The names the setting had before.
    #[must_use]
    pub fn with_former_names(mut self, former_names: Vec<String>) -> Self {
        self.former_names = former_names;
        self
    }

    /// Checks the setting against the rules of its kind.
    pub fn validate(&self) -> Result<(), SettingError> {
        let invalid = |message| SettingError::new(SettingErrorCode::InvalidSchema, message);
        if !is_canonical_name(&self.name) {
            return Err(invalid("field name must be nonempty canonical snake case"));
        }
        let mut former = BTreeSet::new();
        for name in &self.former_names {
            if !is_canonical_name(name) {
                return Err(invalid("former name must be nonempty canonical snake case"));
            }
            if name == &self.name || !former.insert(name) {
                return Err(invalid("former names must differ from the name and from each other"));
            }
        }
        if self.blend == SettingBlend::Lerp
            && !matches!(
                self.value_kind,
                SettingValueKind::Float
                    | SettingValueKind::Vector2
                    | SettingValueKind::Vector3
                    | SettingValueKind::Vector4
                    | SettingValueKind::Color
            )
        {
            return Err(invalid("Lerp requires a floating value kind"));
        }
        if (self.value_kind == SettingValueKind::NameReference)
            != self.name_scope.as_ref().is_some_and(|s| !s.is_empty())
            || (self.value_kind != SettingValueKind::NameReference && self.name_scope.is_some())
        {
            return Err(invalid(
                "NameReference requires a name scope; other kinds cannot have one",
            ));
        }
        if (self.value_kind == SettingValueKind::AssetReference)
            != self.asset_type.as_ref().is_some_and(|s| !s.is_empty())
            || (self.value_kind != SettingValueKind::AssetReference && self.asset_type.is_some())
        {
            return Err(invalid("AssetReference requires its expected asset type"));
        }
        if let Some(range) = self.range {
            range.validate()?;
            if self.default_value.components_inline().1 == 0 {
                return Err(invalid("range requires a numeric kind"));
            }
        }
        let mut names = BTreeSet::new();
        let mut values = BTreeSet::new();
        for entry in &self.enum_values {
            if entry.name.is_empty() || !names.insert(&entry.name) || !values.insert(entry.value) {
                return Err(invalid("enum names and values must be unique and nonempty"));
            }
        }
        if (self.value_kind == SettingValueKind::Enum) == self.enum_values.is_empty() {
            return Err(invalid("only Enum declares a nonempty enum domain"));
        }
        self.validate_value(&self.default_value).map_err(|mut error| {
            error.code = SettingErrorCode::InvalidSchema;
            error
        })
    }

    /// Checks `value` against this field's kind, range, enum domain and
    /// finiteness.
    pub fn validate_value(&self, value: &SettingValue) -> Result<(), SettingError> {
        let invalid = |message| SettingError::new(SettingErrorCode::InvalidValue, message);
        if value.kind() != self.value_kind {
            return Err(invalid("field value kind differs from schema"));
        }
        let (components, count) = value.components_inline();
        for &component in &components[..count] {
            if !component.is_finite() {
                return Err(invalid("field value must be finite"));
            }
            if self
                .range
                .is_some_and(|r| r.min.is_some_and(|m| component < m) || r.max.is_some_and(|m| component > m))
            {
                return Err(invalid("field value is outside its inclusive range"));
            }
        }
        if let SettingValue::Enum(value) = value
            && !self.enum_values.iter().any(|entry| entry.value == *value)
        {
            return Err(invalid("value is outside the declared enum domain"));
        }
        Ok(())
    }
}

/// A type's stable identity and its ordered fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SettingSchema {
    pub type_name: String,
    pub fields: Vec<SettingField>,
}

impl SettingSchema {
    pub fn new(type_name: String, fields: Vec<SettingField>) -> Result<Self, SettingError> {
        let schema = Self { type_name, fields };
        schema.validate()?;
        Ok(schema)
    }

    pub fn validate(&self) -> Result<(), SettingError> {
        if self.type_name.trim().is_empty() {
            return Err(SettingError::new(
                SettingErrorCode::InvalidSchema,
                "schema needs a stable type name",
            ));
        }
        let mut names = BTreeSet::new();
        for field in &self.fields {
            if !names.insert(field.name.as_str()) {
                return Err(
                    SettingError::new(SettingErrorCode::InvalidSchema, "duplicate field name")
                        .context(&self.type_name, Some(&field.name)),
                );
            }
            field
                .validate()
                .map_err(|e| e.context(&self.type_name, Some(&field.name)))?;
        }
        let mut former = BTreeSet::new();
        for field in &self.fields {
            for name in &field.former_names {
                if names.contains(name.as_str()) || !former.insert(name.as_str()) {
                    return Err(SettingError::new(
                        SettingErrorCode::InvalidSchema,
                        "a former name must not be another field's name or another field's former name",
                    )
                    .context(&self.type_name, Some(name)));
                }
            }
        }
        Ok(())
    }

    /// The index of the field called `name`: the current name first, then
    /// former names.
    pub fn field_index(&self, name: &str) -> Option<usize> {
        self.fields.iter().position(|f| f.name == name).or_else(|| {
            self.fields
                .iter()
                .position(|f| f.former_names.iter().any(|n| n == name))
        })
    }
}
