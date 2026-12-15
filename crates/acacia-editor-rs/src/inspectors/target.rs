use std::fmt;

use acacia_editor_protocol::field_path::{FieldPathSeg, parse_field_path};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

/// Why reading or editing a component field through [`InspectorTarget`] failed.
#[derive(Debug)]
pub enum InspectorTargetError {
    ComponentValuesNotObject,
    InvalidPath { path: String },
    MissingField { field: String },
    DecodeField(serde_json::Error),
    EncodeField(serde_json::Error),
    UnsupportedValueType,
}

impl fmt::Display for InspectorTargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ComponentValuesNotObject => f.write_str("Component values must be an object"),
            Self::InvalidPath { path } => write!(f, "Invalid property path '{path}'"),
            Self::MissingField { field } => write!(f, "The component has no serialized field '{field}'"),
            Self::DecodeField(error) | Self::EncodeField(error) => fmt::Display::fmt(error, f),
            Self::UnsupportedValueType => f.write_str("Inspector targets set scalar, enum and vector values"),
        }
    }
}

impl std::error::Error for InspectorTargetError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::DecodeField(error) | Self::EncodeField(error) => Some(error),
            Self::ComponentValuesNotObject
            | Self::InvalidPath { .. }
            | Self::MissingField { .. }
            | Self::UnsupportedValueType => None,
        }
    }
}

type Fix = Box<dyn FnOnce(&mut InspectorTarget) -> Result<(), Box<dyn std::error::Error + Send + Sync>>>;
pub enum ValidationResult {
    Ok,
    Refuse { message: String, fix: Option<Fix> },
}
impl ValidationResult {
    pub fn refuse(message: impl Into<String>, fix: Option<Fix>) -> Self {
        Self::Refuse {
            message: message.into(),
            fix,
        }
    }
}

pub struct InspectorTarget {
    values: Value,
    pub(super) edits: Vec<Value>,
}
impl InspectorTarget {
    pub(super) fn new(values: Value) -> Result<Self, InspectorTargetError> {
        if !values.is_object() {
            return Err(InspectorTargetError::ComponentValuesNotObject);
        }
        Ok(Self { values, edits: vec![] })
    }
    pub fn path(&self, field: &str) -> Result<String, InspectorTargetError> {
        parse_target_path(field)?;
        Ok(field.into())
    }
    pub fn get<T: DeserializeOwned>(&self, field: &str) -> Result<T, InspectorTargetError> {
        let mut value = &self.values;
        for segment in parse_target_path(field)? {
            value = segment_get(&segment, value).ok_or_else(|| InspectorTargetError::MissingField {
                field: field.to_owned(),
            })?;
        }
        serde_json::from_value(value.clone()).map_err(InspectorTargetError::DecodeField)
    }
    pub fn set<T: Serialize>(&mut self, field: &str, value: T) -> Result<(), InspectorTargetError> {
        let value = serde_json::to_value(value).map_err(InspectorTargetError::EncodeField)?;
        let text = match &value {
            Value::String(text) => text.clone(),
            Value::Bool(_) | Value::Number(_) => value.to_string(),
            Value::Array(values) if (2..=4).contains(&values.len()) && values.iter().all(Value::is_number) => {
                values.iter().map(Value::to_string).collect::<Vec<_>>().join(",")
            }
            _ => return Err(InspectorTargetError::UnsupportedValueType),
        };
        let mut target = &mut self.values;
        for segment in parse_target_path(field)? {
            target = segment_get_mut(&segment, target).ok_or_else(|| InspectorTargetError::MissingField {
                field: field.to_owned(),
            })?;
        }
        *target = value;
        self.edits.retain(|edit| edit["path"] != field);
        self.edits.push(json!({"path": field, "value": text}));
        Ok(())
    }
}

fn segment_get<'a>(segment: &FieldPathSeg, value: &'a Value) -> Option<&'a Value> {
    match segment {
        FieldPathSeg::Key(name) => value.get(name),
        FieldPathSeg::Index(index) => value.get(*index),
    }
}

fn segment_get_mut<'a>(segment: &FieldPathSeg, value: &'a mut Value) -> Option<&'a mut Value> {
    match segment {
        FieldPathSeg::Key(name) => value.get_mut(name),
        FieldPathSeg::Index(index) => value.get_mut(*index),
    }
}

fn parse_target_path(field: &str) -> Result<Vec<FieldPathSeg>, InspectorTargetError> {
    parse_field_path(field).ok_or_else(|| InspectorTargetError::InvalidPath { path: field.to_owned() })
}

#[cfg(test)]
#[path = "../tests/inspectors_target.rs"]
mod tests;
