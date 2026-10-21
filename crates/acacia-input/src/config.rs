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
    custom_value_schema_hash, custom_value_type_id, AccessibilityMode, ActionType, ActionValueType,
    CustomValueActuation, CustomValueActuationMode, CustomValueFieldSchema, CustomValueSchema,
};

// ---------------------------------------------------------------------------
// Serde structs for TOML parsing
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub struct TomlRoot {
    pub input: Option<InputConfig>,
    #[serde(rename = "valueTypes", default)]
    pub value_types: StdHashMap<String, TomlValueType>,
}

#[derive(Debug, Deserialize)]
pub struct InputConfig {
    pub log_capacity: Option<usize>,
    pub default_scheme: Option<String>,
    pub simulate_touch: Option<bool>,
    #[serde(default)]
    pub schemes: StdHashMap<String, TomlScheme>,
    #[serde(default)]
    pub maps: StdHashMap<String, TomlActionMap>,
    #[serde(default)]
    pub accessibility: Option<TomlAccessibility>,
    #[serde(rename = "valueTypes", default)]
    pub value_types: StdHashMap<String, TomlValueType>,
}

#[derive(Debug, Deserialize)]
pub struct TomlScheme {
    pub devices: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct TomlActionMap {
    #[serde(default)]
    pub default: bool,
    #[serde(default)]
    pub actions: StdHashMap<String, TomlAction>,
}

#[derive(Debug, Deserialize)]
pub struct TomlAction {
    #[serde(rename = "type")]
    pub action_type: String,
    pub value: Option<String>,
    #[serde(default)]
    pub bindings: Vec<TomlBinding>,
}

#[derive(Debug, Deserialize)]
pub struct TomlBinding {
    pub scheme: Option<String>,
    pub path: Option<String>,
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
    #[cfg(any(feature = "authoring", test))]
    #[error("TOML parse error: {0}")]
    TomlParse(#[from] toml::de::Error),
    #[error("value conversion error: {0}")]
    Value(#[from] acacia_binary::ValueError),
    #[error("missing [input] section")]
    MissingInputSection,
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
    #[error("binding has neither path nor composite")]
    EmptyBinding,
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
        "Wasd" => Ok(CompositeBinding::Wasd),
        "ArrowKeys" => Ok(CompositeBinding::ArrowKeys),
        "DpadButtons" => Ok(CompositeBinding::DpadButtons),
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
        "Custom" => {
            let p = parts.ok_or_else(|| {
                InputConfigError::UnknownComposite(
                    "Custom requires parts.up/down/left/right".to_string(),
                )
            })?;
            let up = p.up.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite("Custom missing parts.up".to_string())
            })?;
            let down = p.down.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite("Custom missing parts.down".to_string())
            })?;
            let left = p.left.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite("Custom missing parts.left".to_string())
            })?;
            let right = p.right.clone().ok_or_else(|| {
                InputConfigError::UnknownComposite("Custom missing parts.right".to_string())
            })?;
            Ok(CompositeBinding::Custom {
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
    pub fn from_toml(s: &str) -> Result<InputConfig, InputConfigError> {
        let root: TomlRoot = toml::from_str(s).map_err(InputConfigError::TomlParse)?;
        let mut input = root.input.ok_or(InputConfigError::MissingInputSection)?;
        input.value_types.extend(root.value_types);
        Ok(input)
    }

    /// Build an `InputConfig` directly from a baked settings value.
    pub fn from_value(value: acacia_binary::Value) -> Result<InputConfig, InputConfigError> {
        let root: TomlRoot = acacia_binary::from_value(value)?;
        let mut input = root.input.ok_or(InputConfigError::MissingInputSection)?;
        input.value_types.extend(root.value_types);
        Ok(input)
    }

    /// Parse an `InputConfig` directly from TOML without requiring the `[input]`
    /// wrapper. Used by `InputActionMapAsset` where the file IS the input config.
    #[cfg(any(feature = "authoring", test))]
    pub fn from_asset_toml(s: &str) -> Result<InputConfig, InputConfigError> {
        toml::from_str(s).map_err(InputConfigError::TomlParse)
    }

    pub fn build(
        &self,
        interner: &mut ControlPathInterner,
    ) -> Result<(ActionMapSet, AccessibilityConfig, usize), InputConfigError> {
        let log_capacity = self.log_capacity.unwrap_or(120);

        // Build control schemes.
        let schemes: Vec<ControlScheme> = self
            .schemes
            .iter()
            .map(|(name, toml_scheme)| ControlScheme {
                name: name.clone(),
                devices: toml_scheme.devices.clone(),
            })
            .collect();

        // Build action maps.
        let mut action_map_set = ActionMapSet::new();
        action_map_set.schemes = schemes;
        action_map_set.active_scheme = self.default_scheme.clone();
        for (name, toml_value_type) in &self.value_types {
            let schema = parse_value_schema(name, toml_value_type)?;
            action_map_set.value_schemas.insert(schema.type_id, schema);
        }

        for (map_name, toml_map) in &self.maps {
            let mut action_map = ActionMap::new(map_name.clone());
            action_map.default = toml_map.default;

            for (action_name, toml_action) in &toml_map.actions {
                let action_type = parse_action_type(&toml_action.action_type)?;
                let value_type = toml_action
                    .value
                    .as_deref()
                    .map(ActionValueType::from_editor_name)
                    .unwrap_or_else(|| ActionValueType::from_action_type(action_type));
                if let ActionValueType::Custom(name) = &value_type {
                    let type_id = custom_value_type_id(name);
                    if !action_map_set.value_schemas.contains_key(&type_id) {
                        return Err(InputConfigError::UnknownValueType(name.clone()));
                    }
                }

                // Intern "MapName/ActionName" as the canonical path for the action.
                let action_path = format!("{}/{}", map_name, action_name);
                let raw_id = interner.intern(&action_path);
                let action_id = ActionId(raw_id);

                let action_def = ActionDef {
                    name: action_name.clone(),
                    action_type,
                    value_type,
                    action_id,
                };
                action_map.actions.insert(action_name.clone(), action_def);

                // Parse bindings for this action.
                let mut bindings: Vec<Binding> = Vec::new();
                for toml_binding in &toml_action.bindings {
                    let source = if let Some(composite_name) = &toml_binding.composite {
                        let composite =
                            parse_composite(composite_name, toml_binding.parts.as_ref())?;
                        BindingSource::Composite(composite)
                    } else if let Some(path) = &toml_binding.path {
                        BindingSource::Simple { path: path.clone() }
                    } else {
                        return Err(InputConfigError::EmptyBinding);
                    };

                    let processors = parse_processors(&toml_binding.processors)?;
                    let scheme = toml_binding.scheme.clone().unwrap_or_default();
                    let interaction = toml_binding
                        .interaction
                        .as_deref()
                        .map(parse_interaction)
                        .transpose()
                        .map_err(InputConfigError::InteractionError)?;

                    bindings.push(Binding {
                        source,
                        scheme,
                        processors,
                        interaction,
                    });
                }

                if !bindings.is_empty() {
                    action_map.bindings.insert(action_id, bindings);
                }
            }

            action_map_set.maps.insert(map_name.clone(), action_map);
        }

        // Build accessibility config.
        let mut accessibility_config = AccessibilityConfig::default();
        if let Some(toml_accessibility) = &self.accessibility {
            for (map_name, action_overrides) in &toml_accessibility.overrides {
                for (action_name, toml_override) in action_overrides {
                    let action_path = format!("{}/{}", map_name, action_name);
                    if let Some(raw_id) = interner.lookup(&action_path) {
                        let action_id = ActionId(raw_id);
                        let mode = parse_accessibility_mode(&toml_override.mode)?;
                        accessibility_config.overrides.insert(action_id, mode);
                    }
                }
            }
        }

        Ok((action_map_set, accessibility_config, log_capacity))
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/config/mod.rs"]
mod tests;
