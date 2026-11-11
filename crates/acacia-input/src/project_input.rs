//! The project settings `[input]` table. Builds with and without action maps
//! parse it through the same strict struct, so both refuse the same tables.

use std::collections::HashMap as StdHashMap;

use acacia_binary::Value;
use serde::Deserialize;

/// The keys the project settings `[input]` table defines.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectInput {
    pub log_capacity: Option<usize>,
    pub simulate_touch: Option<bool>,
    pub schemes: Option<Value>,
    pub accessibility: Option<TomlAccessibility>,
    #[serde(rename = "valueTypes", default)]
    pub value_types: StdHashMap<String, TomlValueType>,
}

#[derive(Debug, Deserialize)]
pub struct TomlAccessibility {
    #[serde(default)]
    pub overrides: StdHashMap<String, StdHashMap<String, TomlAccessibilityOverride>>,
}

#[derive(Debug, Deserialize)]
pub struct TomlAccessibilityOverride {
    pub mode: String,
}

#[derive(Debug, Deserialize)]
pub struct TomlValueType {
    pub actuation: Option<TomlValueActuation>,
    #[serde(default)]
    pub fields: Vec<TomlValueTypeField>,
}

#[derive(Debug, Deserialize)]
pub struct TomlValueTypeField {
    pub name: String,
    #[serde(rename = "type")]
    pub field_type: String,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum TomlValueActuation {
    Named(String),
    Field(TomlValueActuationField),
}

#[derive(Debug, Deserialize)]
pub struct TomlValueActuationField {
    pub field: String,
    pub equals: Option<bool>,
    pub mode: Option<String>,
    pub threshold: Option<f32>,
}
