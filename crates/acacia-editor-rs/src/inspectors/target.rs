use acacia_editor_protocol::field_path::{FieldPathSeg, parse_field_path};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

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
    pub(super) fn new(values: Value) -> Result<Self, String> {
        if !values.is_object() {
            return Err("Component values must be an object".into());
        }
        Ok(Self { values, edits: vec![] })
    }
    pub fn path(&self, field: &str) -> Result<String, String> {
        parse_target_path(field)?;
        Ok(field.into())
    }
    pub fn get<T: DeserializeOwned>(&self, field: &str) -> Result<T, String> {
        let mut value = &self.values;
        for segment in parse_target_path(field)? {
            value = segment_get(&segment, value).ok_or_else(|| missing(field))?;
        }
        serde_json::from_value(value.clone()).map_err(|error| error.to_string())
    }
    pub fn set<T: Serialize>(&mut self, field: &str, value: T) -> Result<(), String> {
        let value = serde_json::to_value(value).map_err(|error| error.to_string())?;
        let text = match &value {
            Value::String(text) => text.clone(),
            Value::Bool(_) | Value::Number(_) => value.to_string(),
            Value::Array(values) if (2..=4).contains(&values.len()) && values.iter().all(Value::is_number) => {
                values.iter().map(Value::to_string).collect::<Vec<_>>().join(",")
            }
            _ => return Err("Inspector targets set scalar, enum and vector values".into()),
        };
        let mut target = &mut self.values;
        for segment in parse_target_path(field)? {
            target = segment_get_mut(&segment, target).ok_or_else(|| missing(field))?;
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

fn missing(field: &str) -> String {
    format!("The component has no serialized field '{field}'")
}

fn parse_target_path(field: &str) -> Result<Vec<FieldPathSeg>, String> {
    parse_field_path(field).ok_or_else(|| format!("Invalid property path '{field}'"))
}

#[cfg(test)]
#[path = "../tests/inspectors_target.rs"]
mod tests;
