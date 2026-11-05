use std::collections::HashMap as StdHashMap;

use serde::Deserialize;

use crate::accessibility::AccessibilityConfig;
use crate::control_path::{ActionId, ControlPathInterner};
use crate::interaction::parse_interaction;
use crate::mapping::{
    ActionDef, ActionMap, ActionMapSet, Binding, BindingSource, CompositeBinding, ControlScheme,
};
use crate::processor::Processor;
use crate::types::{
    AccessibilityMode, ActionType, ActionValueType, CustomValueActuation, CustomValueActuationMode,
    CustomValueFieldSchema, CustomValueSchema, custom_value_schema_hash, custom_value_type_id,
};

// ---------------------------------------------------------------------------
// Serde structs for TOML parsing
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct InputConfig {
    pub log_capacity: Option<usize>,
    pub simulate_touch: Option<bool>,
    pub schemes: Vec<ControlScheme>,
    project_settings: bool,
    pub maps: StdHashMap<String, TomlActionMap>,
    pub accessibility: Option<TomlAccessibility>,
    pub value_types: StdHashMap<String, TomlValueType>,
}

#[derive(Debug, Deserialize)]
pub struct TomlActionMap {
    pub id: Option<String>,
    #[serde(default)]
    pub default: bool,
    #[serde(default)]
    pub actions: StdHashMap<String, TomlAction>,
}

#[derive(Debug, Deserialize)]
pub struct TomlAction {
    pub id: Option<String>,
    #[serde(rename = "type")]
    pub action_type: String,
    pub value: Option<String>,
    #[serde(default)]
    pub bindings: Vec<TomlBinding>,
}

#[derive(Debug, Deserialize)]
pub struct TomlBinding {
    pub id: Option<String>,
    pub scheme: Option<String>,
    pub path: Option<String>,
    /// A role such as `Submit`: the control each device gives it.
    pub usage: Option<String>,
    pub composite: Option<String>,
    pub parts: Option<TomlCompositeParts>,
    #[serde(default)]
    pub processors: Vec<String>,
    pub interaction: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct TomlCompositeParts {
    pub up: Option<String>,
    pub down: Option<String>,
    pub left: Option<String>,
    pub right: Option<String>,
    pub negative: Option<String>,
    pub positive: Option<String>,
    pub modifier: Option<String>,
    pub modifier1: Option<String>,
    pub modifier2: Option<String>,
    pub binding: Option<String>,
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

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
pub enum InputConfigError {
    #[error("binding id must start with a letter and contain no @, # or .: {0}")]
    InvalidBindingId(String),
    #[error("duplicate binding id in one action and scheme: {0}")]
    DuplicateBindingId(String),
    #[error(
        "action maps belong in input assets; remove maps from project settings and load the asset"
    )]
    SettingsMaps,
    #[cfg(any(feature = "authoring", test))]
    #[error("TOML parse error: {0}")]
    TomlParse(#[from] toml::de::Error),
    #[error("value conversion error: {0}")]
    Value(#[from] acacia_binary::ValueError),
    #[error("missing [input] section")]
    MissingInputSection,
    #[error("input identity key must be nonempty and hash to a nonzero id: {0}")]
    InvalidIdentityKey(String),
    #[error("duplicate input map name: {0}")]
    DuplicateMapName(String),
    #[error("duplicate input map key: {0}")]
    DuplicateMapKey(String),
    #[error("duplicate input action key: {0}")]
    DuplicateActionKey(String),
    #[error("input map id collision: {0}")]
    DuplicateMapId(u64),
    #[error("input action id collision: {0}")]
    DuplicateActionId(u64),
    #[error("invalid project control schemes: {0}")]
    InvalidSchemes(String),
    #[error("undeclared project control scheme: {0}")]
    UndeclaredScheme(String),
    #[error("unknown action type: {0}")]
    UnknownActionType(String),
    #[error("unknown composite: {0}")]
    UnknownComposite(String),
    #[error("unknown accessibility mode: {0}")]
    UnknownAccessibilityMode(String),
    #[error("processor parse error: {0}")]
    ProcessorError(String),
    #[error("interaction parse error: {0}")]
    InteractionError(String),
    #[error("binding has none of path, usage and composite")]
    EmptyBinding,
    #[error("binding has more than one of path, usage and composite")]
    AmbiguousBinding,
    #[error("unknown custom input value type: {0}")]
    UnknownValueType(String),
    #[error("unknown field type in custom input value schema: {0}")]
    UnknownValueFieldType(String),
    #[error("invalid custom input value actuation: {0}")]
    InvalidValueActuation(String),
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

fn parse_action_type(s: &str) -> Result<ActionType, InputConfigError> {
    match s {
        "Button" => Ok(ActionType::Button),
        "Axis" => Ok(ActionType::Axis),
        "Vector2" => Ok(ActionType::Vector2),
        "PassThrough" => Ok(ActionType::PassThrough),
        other => Err(InputConfigError::UnknownActionType(other.to_string())),
    }
}

fn parse_accessibility_mode(s: &str) -> Result<AccessibilityMode, InputConfigError> {
    match s {
        "None" => Ok(AccessibilityMode::None),
        "HoldToTap" => Ok(AccessibilityMode::HoldToTap),
        "TapToHold" => Ok(AccessibilityMode::TapToHold),
        "Toggle" => Ok(AccessibilityMode::Toggle),
        "AutoRepeat" => Ok(AccessibilityMode::AutoRepeat),
        other => Err(InputConfigError::UnknownAccessibilityMode(
            other.to_string(),
        )),
    }
}

fn parse_composite(
    name: &str,
    parts: Option<&TomlCompositeParts>,
) -> Result<CompositeBinding, InputConfigError> {
    match name {
        "Wasd" | "ArrowKeys" | "DpadButtons" | "Custom" => Err(InputConfigError::UnknownComposite(
            format!("{name} was removed; use Directions with explicit parts.up/down/left/right"),
        )),
        "TwoKey" => {
            let p = parts.ok_or_else(|| {
                InputConfigError::UnknownComposite(
                    "TwoKey requires parts.negative and parts.positive".to_string(),
                )
            })?;
            let negative = p.negative.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite("TwoKey missing parts.negative".to_string())
            })?;
            let positive = p.positive.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite("TwoKey missing parts.positive".to_string())
            })?;
            Ok(CompositeBinding::TwoKey { negative, positive })
        }
        "Directions" => {
            let p = parts.ok_or_else(|| {
                InputConfigError::UnknownComposite(
                    "Directions requires parts.up/down/left/right".to_string(),
                )
            })?;
            let up = p.up.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite("Directions missing parts.up".to_string())
            })?;
            let down = p.down.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite("Directions missing parts.down".to_string())
            })?;
            let left = p.left.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite("Directions missing parts.left".to_string())
            })?;
            let right = p.right.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite("Directions missing parts.right".to_string())
            })?;
            Ok(CompositeBinding::Directions {
                up,
                down,
                left,
                right,
            })
        }
        "OneModifier" => {
            let p = parts.ok_or_else(|| {
                InputConfigError::UnknownComposite(
                    "OneModifier requires parts.modifier and parts.binding".to_string(),
                )
            })?;
            let modifier = p.modifier.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite("OneModifier missing parts.modifier".to_string())
            })?;
            let binding_path = p.binding.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite("OneModifier missing parts.binding".to_string())
            })?;
            Ok(CompositeBinding::OneModifier {
                modifier,
                binding: binding_path,
            })
        }
        "TwoModifier" => {
            let p = parts.ok_or_else(|| {
                InputConfigError::UnknownComposite(
                    "TwoModifier requires parts.modifier1, parts.modifier2, and parts.binding"
                        .to_string(),
                )
            })?;
            let modifier1 = p.modifier1.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite(
                    "TwoModifier missing parts.modifier1".to_string(),
                )
            })?;
            let modifier2 = p.modifier2.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite(
                    "TwoModifier missing parts.modifier2".to_string(),
                )
            })?;
            let binding_path = p.binding.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite("TwoModifier missing parts.binding".to_string())
            })?;
            Ok(CompositeBinding::TwoModifier {
                modifier1,
                modifier2,
                binding: binding_path,
            })
        }
        other => Err(InputConfigError::UnknownComposite(other.to_string())),
    }
}

fn parse_processors(strings: &[String]) -> Result<Vec<Processor>, InputConfigError> {
    strings
        .iter()
        .map(|s| Processor::parse(s).map_err(|e| InputConfigError::ProcessorError(e.to_string())))
        .collect()
}

fn normalize_value_field_type(field_type: &str) -> Option<&'static str> {
    match field_type {
        "Button" => Some("bool"),
        "Axis" => Some("float"),
        "Int32" => Some("int"),
        "Vector2" => Some("Vector2"),
        "Vector3" => Some("Vector3"),
        "Quaternion" => Some("Quaternion"),
        "Pose" => Some("InputPose"),
        _ => None,
    }
}

fn value_field_size(field_type: &str) -> Option<u32> {
    match field_type {
        "bool" => Some(1),
        "float" => Some(4),
        "int" => Some(4),
        "Vector2" => Some(8),
        "Vector3" => Some(12),
        "Quaternion" => Some(16),
        "InputPose" => Some(28),
        _ => None,
    }
}

fn parse_value_actuation(
    actuation: Option<&TomlValueActuation>,
    fields: &[CustomValueFieldSchema],
) -> Result<CustomValueActuation, InputConfigError> {
    let Some(actuation) = actuation else {
        return Ok(CustomValueActuation::PayloadNonEmpty);
    };

    match actuation {
        TomlValueActuation::Named(name) => match name.as_str() {
            "payload_non_empty" => Ok(CustomValueActuation::PayloadNonEmpty),
            "presence" => Ok(CustomValueActuation::Presence),
            "none" => Ok(CustomValueActuation::None),
            other => Err(InputConfigError::InvalidValueActuation(format!(
                "unknown actuation mode '{other}'"
            ))),
        },
        TomlValueActuation::Field(field) => {
            let Some(schema_field) = fields
                .iter()
                .find(|schema_field| schema_field.name == field.field)
            else {
                return Err(InputConfigError::InvalidValueActuation(format!(
                    "field '{}' does not exist",
                    field.field
                )));
            };

            if field.equals.is_some() && (field.mode.is_some() || field.threshold.is_some()) {
                return Err(InputConfigError::InvalidValueActuation(format!(
                    "field '{}' cannot combine equals with mode or threshold",
                    field.field
                )));
            }

            let mode = if let Some(expected) = field.equals {
                if schema_field.field_type != "bool" {
                    return Err(InputConfigError::InvalidValueActuation(format!(
                        "field '{}' must be bool when equals is used",
                        field.field
                    )));
                }
                CustomValueActuationMode::BoolEquals(expected)
            } else if let Some(mode) = &field.mode {
                match mode.as_str() {
                    "non_default" => {
                        if field.threshold.is_some() {
                            return Err(InputConfigError::InvalidValueActuation(format!(
                                "field '{}' cannot specify threshold with non_default mode",
                                field.field
                            )));
                        }
                        CustomValueActuationMode::NonDefault
                    }
                    "threshold" => {
                        let Some(threshold) = field.threshold else {
                            return Err(InputConfigError::InvalidValueActuation(format!(
                                "field '{}' threshold mode requires threshold",
                                field.field
                            )));
                        };
                        parse_threshold_actuation(&field.field, schema_field, threshold)?
                    }
                    other => {
                        return Err(InputConfigError::InvalidValueActuation(format!(
                            "unknown field actuation mode '{other}'"
                        )));
                    }
                }
            } else if let Some(threshold) = field.threshold {
                parse_threshold_actuation(&field.field, schema_field, threshold)?
            } else {
                CustomValueActuationMode::NonDefault
            };

            Ok(CustomValueActuation::Field {
                name: field.field.clone(),
                mode,
            })
        }
    }
}

fn parse_threshold_actuation(
    field_name: &str,
    schema_field: &CustomValueFieldSchema,
    threshold: f32,
) -> Result<CustomValueActuationMode, InputConfigError> {
    if !threshold.is_finite() || threshold < 0.0 {
        return Err(InputConfigError::InvalidValueActuation(format!(
            "field '{field_name}' threshold must be a finite non-negative number"
        )));
    }

    match schema_field.field_type.as_str() {
        "float" | "int" | "Vector2" | "Vector3" | "Quaternion" => {
            Ok(CustomValueActuationMode::Threshold(threshold))
        }
        "bool" => Err(InputConfigError::InvalidValueActuation(format!(
            "field '{field_name}' cannot use threshold mode because bool fields use equals"
        ))),
        "InputPose" => Err(InputConfigError::InvalidValueActuation(format!(
            "field '{field_name}' cannot use threshold mode because pose has mixed position and rotation units"
        ))),
        other => Err(InputConfigError::InvalidValueActuation(format!(
            "field '{field_name}' cannot use threshold mode for field type '{other}'"
        ))),
    }
}

fn parse_value_schema(
    name: &str,
    toml_value_type: &TomlValueType,
) -> Result<CustomValueSchema, InputConfigError> {
    let mut fields = Vec::with_capacity(toml_value_type.fields.len());
    let mut offset = 0_u32;
    let mut hash_fields = Vec::with_capacity(toml_value_type.fields.len());

    for toml_field in &toml_value_type.fields {
        let Some(normalized_type) = normalize_value_field_type(&toml_field.field_type) else {
            return Err(InputConfigError::UnknownValueFieldType(
                toml_field.field_type.clone(),
            ));
        };
        let size = value_field_size(normalized_type).ok_or_else(|| {
            InputConfigError::UnknownValueFieldType(toml_field.field_type.clone())
        })?;
        fields.push(CustomValueFieldSchema {
            name: toml_field.name.clone(),
            field_type: normalized_type.to_string(),
            offset,
            size,
        });
        hash_fields.push((toml_field.name.as_str(), normalized_type));
        offset += size;
    }

    let actuation = parse_value_actuation(toml_value_type.actuation.as_ref(), &fields)?;

    Ok(CustomValueSchema {
        name: name.to_string(),
        type_id: custom_value_type_id(name),
        schema_hash: custom_value_schema_hash(name, hash_fields),
        payload_size: offset,
        fields,
        actuation,
    })
}

// ---------------------------------------------------------------------------
// Main impl
// ---------------------------------------------------------------------------

impl InputConfig {
    #[cfg(any(feature = "authoring", test))]
    pub fn from_toml(source: &str) -> Result<Self, InputConfigError> {
        let table = acacia_app::settings::decode_authored_settings_table(source.as_bytes())
            .map_err(InputConfigError::InvalidSchemes)?;
        Self::project_from_table(table)
    }
    pub fn from_value(value: acacia_binary::Value) -> Result<Self, InputConfigError> {
        let table = value
            .as_table()
            .cloned()
            .ok_or(InputConfigError::MissingInputSection)?;
        Self::project_from_table(table)
    }
    #[cfg(any(feature = "authoring", test))]
    pub fn from_asset_toml(source: &str) -> Result<Self, InputConfigError> {
        toml::from_str(source).map_err(InputConfigError::TomlParse)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/config/mod.rs"]
mod tests;

mod build;

mod schemes;
