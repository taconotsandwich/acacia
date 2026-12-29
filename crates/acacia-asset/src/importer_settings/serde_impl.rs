use alloc::collections::BTreeMap;
use core::fmt;
use core::marker::PhantomData;

use acacia_binary::{Table, Value};
use serde::de::{Error as _, MapAccess, Visitor};
use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{
    ImporterSettingField, ImporterSettingType, ImporterSettings, ImporterSettingsError, ImporterSettingsSchema,
    validate_type_schema, value_type_name,
};

impl Serialize for ImporterSettings {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.values.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ImporterSettings {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        match Value::deserialize(deserializer)? {
            Value::Table(values) => Self::new(values).map_err(D::Error::custom),
            value => Err(D::Error::custom(ImporterSettingsError::RootMustBeObject {
                actual: value_type_name(&value),
            })),
        }
    }
}

impl Serialize for ImporterSettingType {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        validate_type_schema(self, "$").map_err(S::Error::custom)?;
        setting_type_to_value(self).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ImporterSettingType {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        setting_type_from_value(value).map_err(D::Error::custom)
    }
}

fn setting_type_to_value(setting_type: &ImporterSettingType) -> Value {
    let mut fields = Table::new();
    let name = match setting_type {
        ImporterSettingType::Boolean => "boolean",
        ImporterSettingType::Integer { minimum, maximum } => {
            if let Some(minimum) = minimum {
                fields.insert("minimum".to_owned(), Value::Integer(*minimum));
            }
            if let Some(maximum) = maximum {
                fields.insert("maximum".to_owned(), Value::Integer(*maximum));
            }
            "integer"
        }
        ImporterSettingType::Float { minimum, maximum } => {
            if let Some(minimum) = minimum {
                fields.insert("minimum".to_owned(), Value::Float(*minimum));
            }
            if let Some(maximum) = maximum {
                fields.insert("maximum".to_owned(), Value::Float(*maximum));
            }
            "float"
        }
        ImporterSettingType::String => "string",
        ImporterSettingType::Choice { values } => {
            fields.insert(
                "values".to_owned(),
                Value::Array(values.iter().cloned().map(Value::String).collect()),
            );
            "choice"
        }
        ImporterSettingType::Array { element } => {
            fields.insert("element".to_owned(), setting_type_to_value(element));
            "array"
        }
        ImporterSettingType::Object { fields: object_fields } => {
            fields.insert(
                "fields".to_owned(),
                Value::Table(
                    object_fields
                        .iter()
                        .map(|(key, value)| (key.clone(), setting_type_to_value(value)))
                        .collect(),
                ),
            );
            "object"
        }
        ImporterSettingType::Map { value } => {
            fields.insert("value".to_owned(), setting_type_to_value(value));
            "map"
        }
        ImporterSettingType::Optional { value, default } => {
            fields.insert("value".to_owned(), setting_type_to_value(value));
            fields.insert("default".to_owned(), default.clone());
            "optional"
        }
    };
    fields.insert("type".to_owned(), Value::String(name.to_owned()));
    Value::Table(fields)
}

fn setting_type_from_value(value: Value) -> Result<ImporterSettingType, ImporterSettingsError> {
    let Value::Table(mut fields) = value else {
        return Err(schema_error("setting type must be an object"));
    };
    let name = take_string(&mut fields, "type")?;
    let setting_type = match name.as_str() {
        "boolean" => ImporterSettingType::Boolean,
        "integer" => ImporterSettingType::Integer {
            minimum: take_optional_integer(&mut fields, "minimum")?,
            maximum: take_optional_integer(&mut fields, "maximum")?,
        },
        "float" => ImporterSettingType::Float {
            minimum: take_optional_float(&mut fields, "minimum")?,
            maximum: take_optional_float(&mut fields, "maximum")?,
        },
        "string" => ImporterSettingType::String,
        "choice" => {
            let values = match take_required(&mut fields, "values")? {
                Value::Array(values) => values
                    .into_iter()
                    .map(|value| match value {
                        Value::String(value) => Ok(value),
                        _ => Err(schema_error("choice values must be strings")),
                    })
                    .collect::<Result<Vec<_>, _>>()?,
                _ => return Err(schema_error("choice values must be an array")),
            };
            ImporterSettingType::Choice { values }
        }
        "array" => ImporterSettingType::Array {
            element: Box::new(setting_type_from_value(take_required(&mut fields, "element")?)?),
        },
        "object" => {
            let Value::Table(object_fields) = take_required(&mut fields, "fields")? else {
                return Err(schema_error("object fields must be an object"));
            };
            let fields = object_fields
                .into_iter()
                .map(|(key, value)| Ok((key, setting_type_from_value(value)?)))
                .collect::<Result<BTreeMap<_, _>, ImporterSettingsError>>()?;
            ImporterSettingType::Object { fields }
        }
        "map" => ImporterSettingType::Map {
            value: Box::new(setting_type_from_value(take_required(&mut fields, "value")?)?),
        },
        "optional" => ImporterSettingType::Optional {
            value: Box::new(setting_type_from_value(take_required(&mut fields, "value")?)?),
            default: take_required(&mut fields, "default")?,
        },
        name => {
            return Err(schema_error(format!("unknown importer setting type '{name}'")));
        }
    };
    reject_unknown_fields(&fields)?;
    validate_type_schema(&setting_type, "$")?;
    Ok(setting_type)
}

fn take_required(fields: &mut Table, key: &str) -> Result<Value, ImporterSettingsError> {
    fields
        .remove(key)
        .ok_or_else(|| schema_error(format!("missing '{key}'")))
}

fn take_string(fields: &mut Table, key: &str) -> Result<String, ImporterSettingsError> {
    match take_required(fields, key)? {
        Value::String(value) => Ok(value),
        _ => Err(schema_error(format!("'{key}' must be a string"))),
    }
}

fn take_optional_integer(fields: &mut Table, key: &str) -> Result<Option<i64>, ImporterSettingsError> {
    match fields.remove(key) {
        Some(Value::Integer(value)) => Ok(Some(value)),
        Some(_) => Err(schema_error(format!("'{key}' must be an integer"))),
        None => Ok(None),
    }
}

fn take_optional_float(fields: &mut Table, key: &str) -> Result<Option<f64>, ImporterSettingsError> {
    match fields.remove(key) {
        Some(Value::Float(value)) => Ok(Some(value)),
        Some(_) => Err(schema_error(format!("'{key}' must be a float"))),
        None => Ok(None),
    }
}

fn reject_unknown_fields(fields: &Table) -> Result<(), ImporterSettingsError> {
    if let Some(key) = fields.keys().next() {
        Err(schema_error(format!("unknown field '{key}'")))
    } else {
        Ok(())
    }
}

fn schema_error(reason: impl Into<String>) -> ImporterSettingsError {
    ImporterSettingsError::InvalidSchema {
        path: "$".to_owned(),
        reason: reason.into(),
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Serialize)]
#[serde(deny_unknown_fields)]
struct SettingFieldRef<'a> {
    setting_type: &'a ImporterSettingType,
    default: &'a Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    label: Option<&'a str>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tooltip: Option<&'a str>,
    #[serde(default, skip_serializing_if = "is_false")]
    hidden: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingFieldOwned {
    setting_type: ImporterSettingType,
    default: Value,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    tooltip: Option<String>,
    #[serde(default)]
    hidden: bool,
}

impl Serialize for ImporterSettingField {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        SettingFieldRef {
            setting_type: &self.setting_type,
            default: &self.default,
            label: self.label.as_deref(),
            tooltip: self.tooltip.as_deref(),
            hidden: self.hidden,
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ImporterSettingField {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let field = SettingFieldOwned::deserialize(deserializer)?;
        let mut built = Self::new(field.setting_type, field.default).map_err(D::Error::custom)?;
        if let Some(label) = field.label {
            built = built.with_label(label);
        }
        if let Some(tooltip) = field.tooltip {
            built = built.with_tooltip(tooltip);
        }
        if field.hidden {
            built = built.with_hidden(true);
        }
        Ok(built)
    }
}

impl Serialize for ImporterSettingsSchema {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        self.fields.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ImporterSettingsSchema {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let fields = StrictMap::<ImporterSettingField>::deserialize(deserializer)?;
        Self::new(fields.0).map_err(D::Error::custom)
    }
}

struct StrictMap<T>(BTreeMap<String, T>);

impl<'de, T> Deserialize<'de> for StrictMap<T>
where
    T: Deserialize<'de>,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_map(StrictMapVisitor(PhantomData))
    }
}

struct StrictMapVisitor<T>(PhantomData<T>);

impl<'de, T> Visitor<'de> for StrictMapVisitor<T>
where
    T: Deserialize<'de>,
{
    type Value = StrictMap<T>;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a string-keyed importer settings schema object")
    }

    fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut fields = BTreeMap::new();
        while let Some(key) = map.next_key::<String>()? {
            if fields.contains_key(&key) {
                return Err(A::Error::custom(format!("duplicate importer setting key '{key}'")));
            }
            let value = map.next_value::<T>()?;
            fields.insert(key, value);
        }
        Ok(StrictMap(fields))
    }
}
