use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};

type Fix = Box<dyn FnOnce(&mut InspectorTarget) -> Result<(), String>>;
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
        Ok(Self {
            values,
            edits: vec![],
        })
    }
    pub fn path(&self, field: &str) -> Result<String, String> {
        segments(field)?;
        Ok(field.into())
    }
    pub fn get<T: DeserializeOwned>(&self, field: &str) -> Result<T, String> {
        let mut value = &self.values;
        for segment in segments(field)? {
            value = segment.get(value).ok_or_else(|| missing(field))?;
        }
        serde_json::from_value(value.clone()).map_err(|error| error.to_string())
    }
    pub fn set<T: Serialize>(&mut self, field: &str, value: T) -> Result<(), String> {
        let value = serde_json::to_value(value).map_err(|error| error.to_string())?;
        let text = match &value {
            Value::String(text) => text.clone(),
            Value::Bool(_) | Value::Number(_) => value.to_string(),
            Value::Array(values)
                if (2..=4).contains(&values.len()) && values.iter().all(Value::is_number) =>
            {
                values
                    .iter()
                    .map(Value::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            }
            _ => return Err("Inspector targets set scalar, enum and vector values".into()),
        };
        let mut target = &mut self.values;
        for segment in segments(field)? {
            target = segment.get_mut(target).ok_or_else(|| missing(field))?;
        }
        *target = value;
        self.edits.retain(|edit| edit["path"] != field);
        self.edits.push(json!({"path": field, "value": text}));
        Ok(())
    }
}

enum Segment {
    Name(String),
    Index(usize),
}
impl Segment {
    fn get<'a>(&self, value: &'a Value) -> Option<&'a Value> {
        match self {
            Self::Name(name) => value.get(name),
            Self::Index(index) => value.get(*index),
        }
    }
    fn get_mut<'a>(&self, value: &'a mut Value) -> Option<&'a mut Value> {
        match self {
            Self::Name(name) => value.get_mut(name),
            Self::Index(index) => value.get_mut(*index),
        }
    }
}
fn missing(field: &str) -> String {
    format!("The component has no serialized field '{field}'")
}
fn segments(field: &str) -> Result<Vec<Segment>, String> {
    let invalid = || format!("Invalid property path '{field}'");
    let mut rest = field;
    let mut result = vec![];
    loop {
        let end = rest.find(['.', '[']).unwrap_or(rest.len());
        let name = &rest[..end];
        if name.is_empty() || name.trim() != name || name.contains(']') {
            return Err(invalid());
        }
        result.push(Segment::Name(name.into()));
        rest = &rest[end..];
        while let Some(indexed) = rest.strip_prefix('[') {
            let end = indexed.find(']').ok_or_else(invalid)?;
            let index = indexed[..end].parse::<usize>().map_err(|_| invalid())?;
            result.push(Segment::Index(index));
            rest = &indexed[end + 1..];
        }
        if rest.is_empty() {
            return Ok(result);
        }
        rest = rest.strip_prefix('.').ok_or_else(invalid)?;
    }
}

#[cfg(test)]
#[path = "../tests/inspectors_target.rs"]
mod tests;
