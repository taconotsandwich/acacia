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
    #[error("TOML parse error: {0}")]
    ParseError(#[from] toml::de::Error),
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
        "Button" | "bool" | "Boolean" => Some("bool"),
        "Axis" | "float" | "Single" => Some("float"),
        "int" | "Int32" => Some("int"),
        "Vector2" => Some("Vector2"),
        "Vector3" => Some("Vector3"),
        "Quaternion" => Some("Quaternion"),
        "Pose" | "InputPose" => Some("InputPose"),
        _ => None,
    }
}

fn value_field_size(field_type: &str) -> Option<u32> {
    match normalize_value_field_type(field_type)? {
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
            "PayloadNonEmpty" | "payloadNonEmpty" | "payload_non_empty" | "payload" => {
                Ok(CustomValueActuation::PayloadNonEmpty)
            }
            "Presence" | "presence" => Ok(CustomValueActuation::Presence),
            "None" | "none" => Ok(CustomValueActuation::None),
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
                    "NonDefault" | "nonDefault" | "non_default" => {
                        if field.threshold.is_some() {
                            return Err(InputConfigError::InvalidValueActuation(format!(
                                "field '{}' cannot specify threshold with nonDefault mode",
                                field.field
                            )));
                        }
                        CustomValueActuationMode::NonDefault
                    }
                    "Threshold" | "threshold" => {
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
    pub fn from_toml(s: &str) -> Result<InputConfig, InputConfigError> {
        let root: TomlRoot = toml::from_str(s).map_err(InputConfigError::ParseError)?;
        let mut input = root.input.ok_or(InputConfigError::MissingInputSection)?;
        input.value_types.extend(root.value_types);
        Ok(input)
    }

    /// Parse an `InputConfig` directly from TOML without requiring the `[input]`
    /// wrapper. Used by `InputActionMapAsset` where the file IS the input config.
    pub fn from_asset_toml(s: &str) -> Result<InputConfig, InputConfigError> {
        toml::from_str(s).map_err(InputConfigError::ParseError)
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
mod tests {
    use super::*;

    const MINIMAL_TOML: &str = r#"
[input]
"#;

    const FULL_TOML: &str = r#"
[input]
log_capacity = 120
default_scheme = "KeyboardMouse"

[input.schemes]
KeyboardMouse = { devices = ["Keyboard", "Mouse"] }
Gamepad = { devices = ["Gamepad"] }

[input.maps.Gameplay.actions.Move]
type = "Vector2"

[input.maps.Gameplay.actions.Jump]
type = "Button"

[input.maps.Gameplay.actions.Fire]
type = "Button"

[[input.maps.Gameplay.actions.Move.bindings]]
scheme = "KeyboardMouse"
composite = "Wasd"

[[input.maps.Gameplay.actions.Move.bindings]]
scheme = "Gamepad"
path = "Gamepad/LeftStick"
processors = ["Deadzone(0.15)", "Clamp(1.0)"]

[[input.maps.Gameplay.actions.Jump.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/Space"

[[input.maps.Gameplay.actions.Jump.bindings]]
scheme = "Gamepad"
path = "Gamepad/South"

[input.accessibility.overrides.Gameplay.Jump]
mode = "Toggle"
"#;

    #[test]
    fn parse_minimal_toml_succeeds() {
        let config = InputConfig::from_toml(MINIMAL_TOML).unwrap();
        assert!(config.log_capacity.is_none());
        assert!(config.default_scheme.is_none());
        assert!(config.maps.is_empty());
        assert!(config.schemes.is_empty());
    }

    #[test]
    fn parse_full_toml_succeeds() {
        let config = InputConfig::from_toml(FULL_TOML).unwrap();
        assert_eq!(config.log_capacity, Some(120));
        assert_eq!(config.default_scheme.as_deref(), Some("KeyboardMouse"));
        assert!(config.maps.contains_key("Gameplay"));
        assert!(config.schemes.contains_key("KeyboardMouse"));
        assert!(config.schemes.contains_key("Gamepad"));
    }

    #[test]
    fn parse_composite_wasd_binding() {
        let toml = r#"
[input]

[input.maps.Player.actions.Move]
type = "Vector2"

[[input.maps.Player.actions.Move.bindings]]
scheme = "KeyboardMouse"
composite = "Wasd"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();

        let map = map_set.maps.get("Player").unwrap();
        let action_def = map.actions.get("Move").unwrap();
        let bindings = map.bindings.get(&action_def.action_id).unwrap();
        assert_eq!(bindings.len(), 1);
        assert!(
            matches!(
                &bindings[0].source,
                BindingSource::Composite(CompositeBinding::Wasd)
            ),
            "expected Wasd composite"
        );
    }

    #[test]
    fn parse_two_key_composite_with_parts() {
        let toml = r#"
[input]

[input.maps.Player.actions.Lean]
type = "Axis"

[[input.maps.Player.actions.Lean.bindings]]
composite = "TwoKey"

[input.maps.Player.actions.Lean.bindings.parts]
negative = "Keyboard/Q"
positive = "Keyboard/E"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();

        let map = map_set.maps.get("Player").unwrap();
        let action_def = map.actions.get("Lean").unwrap();
        let bindings = map.bindings.get(&action_def.action_id).unwrap();
        assert_eq!(bindings.len(), 1);
        match &bindings[0].source {
            BindingSource::Composite(CompositeBinding::TwoKey { negative, positive }) => {
                assert_eq!(negative, "Keyboard/Q");
                assert_eq!(positive, "Keyboard/E");
            }
            other => panic!("expected TwoKey composite, got {other:?}"),
        }
    }

    #[test]
    fn parse_accessibility_overrides() {
        let config = InputConfig::from_toml(FULL_TOML).unwrap();
        let mut interner = ControlPathInterner::new();
        let (_, accessibility, _) = config.build(&mut interner).unwrap();

        let jump_path = "Gameplay/Jump";
        let raw_id = interner
            .lookup(jump_path)
            .expect("Jump action should be interned");
        let action_id = ActionId(raw_id);
        let mode = accessibility.overrides.get(&action_id).copied();
        assert_eq!(mode, Some(AccessibilityMode::Toggle));
    }

    #[test]
    fn from_toml_missing_input_section_returns_error() {
        let toml = r#"
[other_section]
key = "value"
"#;
        let result = InputConfig::from_toml(toml);
        assert!(
            matches!(result, Err(InputConfigError::MissingInputSection)),
            "expected MissingInputSection error"
        );
    }

    #[test]
    fn unknown_action_type_returns_error() {
        let toml = r#"
[input]

[input.maps.Player.actions.Fly]
type = "FlyingPig"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let result = config.build(&mut interner);
        assert!(
            matches!(result, Err(InputConfigError::UnknownActionType(_))),
            "expected UnknownActionType error"
        );
    }

    #[test]
    fn unknown_composite_returns_error() {
        let toml = r#"
[input]

[input.maps.Player.actions.Move]
type = "Vector2"

[[input.maps.Player.actions.Move.bindings]]
composite = "Frobnicator"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let result = config.build(&mut interner);
        assert!(
            matches!(result, Err(InputConfigError::UnknownComposite(_))),
            "expected UnknownComposite error"
        );
    }

    #[test]
    fn build_produces_correct_action_map_set_with_action_ids() {
        let config = InputConfig::from_toml(FULL_TOML).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();

        assert!(map_set.maps.contains_key("Gameplay"));
        let map = map_set.maps.get("Gameplay").unwrap();

        assert!(map.actions.contains_key("Move"));
        assert!(map.actions.contains_key("Jump"));
        assert!(map.actions.contains_key("Fire"));

        let move_def = map.actions.get("Move").unwrap();
        assert_eq!(move_def.action_type, ActionType::Vector2);
        assert_eq!(move_def.value_type, ActionValueType::Vector2);

        let jump_def = map.actions.get("Jump").unwrap();
        assert_eq!(jump_def.action_type, ActionType::Button);
        assert_eq!(jump_def.value_type, ActionValueType::Button);

        // ActionIds come from interning "MapName/ActionName".
        let move_path = "Gameplay/Move";
        let expected_id = interner
            .lookup(move_path)
            .expect("Gameplay/Move must be interned");
        assert_eq!(move_def.action_id.0, expected_id);
    }

    #[test]
    fn processor_strings_parsed_correctly() {
        let toml = r#"
[input]

[input.maps.Player.actions.Aim]
type = "Vector2"

[[input.maps.Player.actions.Aim.bindings]]
path = "Gamepad/RightStick"
processors = ["Deadzone(0.15)", "Clamp(1.0)"]
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();

        let map = map_set.maps.get("Player").unwrap();
        let aim_def = map.actions.get("Aim").unwrap();
        let bindings = map.bindings.get(&aim_def.action_id).unwrap();
        assert_eq!(bindings[0].processors.len(), 2);
        assert_eq!(bindings[0].processors[0], Processor::Deadzone(0.15));
        assert_eq!(bindings[0].processors[1], Processor::Clamp(1.0));
    }

    #[test]
    fn default_log_capacity_is_120() {
        let config = InputConfig::from_toml(MINIMAL_TOML).unwrap();
        let mut interner = ControlPathInterner::new();
        let (_, _, log_capacity) = config.build(&mut interner).unwrap();
        assert_eq!(log_capacity, 120);
    }

    #[test]
    fn explicit_log_capacity_is_used() {
        let toml = r#"
[input]
log_capacity = 64
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (_, _, log_capacity) = config.build(&mut interner).unwrap();
        assert_eq!(log_capacity, 64);
    }

    #[test]
    fn active_scheme_set_from_default_scheme() {
        let config = InputConfig::from_toml(FULL_TOML).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();
        assert_eq!(map_set.active_scheme.as_deref(), Some("KeyboardMouse"));
    }

    #[test]
    fn schemes_built_correctly() {
        let config = InputConfig::from_toml(FULL_TOML).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();

        let km = map_set
            .schemes
            .iter()
            .find(|s| s.name == "KeyboardMouse")
            .expect("KeyboardMouse scheme expected");
        assert!(km.devices.contains(&"Keyboard".to_string()));
        assert!(km.devices.contains(&"Mouse".to_string()));

        let gp = map_set
            .schemes
            .iter()
            .find(|s| s.name == "Gamepad")
            .expect("Gamepad scheme expected");
        assert!(gp.devices.contains(&"Gamepad".to_string()));
    }

    #[test]
    fn binding_with_neither_path_nor_composite_returns_error() {
        let toml = r#"
[input]

[input.maps.Player.actions.Jump]
type = "Button"

[[input.maps.Player.actions.Jump.bindings]]
scheme = "KeyboardMouse"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let result = config.build(&mut interner);
        assert!(
            matches!(result, Err(InputConfigError::EmptyBinding)),
            "expected EmptyBinding error"
        );
    }

    #[test]
    fn parse_passthrough_action_type() {
        let toml = r#"
[input]

[input.maps.Debug.actions.AnyInput]
type = "PassThrough"

[[input.maps.Debug.actions.AnyInput.bindings]]
path = "Keyboard/Space"

[[input.maps.Debug.actions.AnyInput.bindings]]
path = "Keyboard/W"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();

        let map = map_set.maps.get("Debug").unwrap();
        let action_def = map.actions.get("AnyInput").unwrap();
        assert_eq!(action_def.action_type, ActionType::PassThrough);
        assert_eq!(action_def.value_type, ActionValueType::None);
    }

    #[test]
    fn action_value_type_can_be_declared_separately_from_action_type() {
        let toml = r#"
[input]

[valueTypes.HandJoint]
fields = [
  { name = "Position", type = "Vector3" },
  { name = "Rotation", type = "Quaternion" },
]

[input.maps.Debug.actions.HandPose]
type = "PassThrough"
value = "Pose"

[input.maps.Debug.actions.CustomJoint]
type = "PassThrough"
value = "HandJoint"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();

        let map = map_set.maps.get("Debug").unwrap();
        let hand_pose = map.actions.get("HandPose").unwrap();
        let custom_joint = map.actions.get("CustomJoint").unwrap();

        assert_eq!(hand_pose.action_type, ActionType::PassThrough);
        assert_eq!(hand_pose.value_type, ActionValueType::Pose);
        assert_eq!(
            custom_joint.value_type,
            ActionValueType::Custom("HandJoint".to_string())
        );
        let schema = map_set
            .custom_value_schema(custom_value_type_id("HandJoint"))
            .expect("HandJoint schema should be registered");
        assert_eq!(schema.payload_size, 28);
        assert_eq!(schema.actuation, CustomValueActuation::PayloadNonEmpty);
    }

    #[test]
    fn custom_value_type_presence_actuation_is_parsed() {
        let toml = r#"
[input]

[valueTypes.Marker]
actuation = "presence"

[input.maps.Debug.actions.Marker]
type = "PassThrough"
value = "Marker"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();
        let schema = map_set
            .custom_value_schema(custom_value_type_id("Marker"))
            .expect("Marker schema should be registered");

        assert_eq!(schema.payload_size, 0);
        assert_eq!(schema.actuation, CustomValueActuation::Presence);
    }

    #[test]
    fn custom_value_type_field_actuation_is_parsed() {
        let toml = r#"
[input]

[valueTypes.HandJoint]
actuation = { field = "Tracked", equals = true }
fields = [
  { name = "Position", type = "Vector3" },
  { name = "Tracked", type = "Button" },
]

[input.maps.Debug.actions.CustomJoint]
type = "PassThrough"
value = "HandJoint"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();
        let schema = map_set
            .custom_value_schema(custom_value_type_id("HandJoint"))
            .expect("HandJoint schema should be registered");

        assert_eq!(
            schema.actuation,
            CustomValueActuation::Field {
                name: "Tracked".to_string(),
                mode: CustomValueActuationMode::BoolEquals(true),
            }
        );
    }

    #[test]
    fn custom_value_type_threshold_actuation_is_parsed() {
        let toml = r#"
[input]

[valueTypes.Grip]
actuation = { field = "Pressure", mode = "threshold", threshold = 0.5 }
fields = [
  { name = "Pressure", type = "Axis" },
]

[input.maps.Debug.actions.Grip]
type = "PassThrough"
value = "Grip"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();
        let schema = map_set
            .custom_value_schema(custom_value_type_id("Grip"))
            .expect("Grip schema should be registered");

        assert_eq!(
            schema.actuation,
            CustomValueActuation::Field {
                name: "Pressure".to_string(),
                mode: CustomValueActuationMode::Threshold(0.5),
            }
        );
    }

    #[test]
    fn custom_value_type_threshold_actuation_rejects_bool_field() {
        let toml = r#"
[input]

[valueTypes.HandJoint]
actuation = { field = "Tracked", mode = "threshold", threshold = 0.5 }
fields = [
  { name = "Tracked", type = "Button" },
]

[input.maps.Debug.actions.CustomJoint]
type = "PassThrough"
value = "HandJoint"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let result = config.build(&mut interner);
        assert!(
            matches!(result, Err(InputConfigError::InvalidValueActuation(_))),
            "expected InvalidValueActuation"
        );
    }

    #[test]
    fn custom_value_type_threshold_actuation_requires_threshold() {
        let toml = r#"
[input]

[valueTypes.Grip]
actuation = { field = "Pressure", mode = "threshold" }
fields = [
  { name = "Pressure", type = "Axis" },
]

[input.maps.Debug.actions.Grip]
type = "PassThrough"
value = "Grip"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let result = config.build(&mut interner);
        assert!(
            matches!(result, Err(InputConfigError::InvalidValueActuation(_))),
            "expected InvalidValueActuation"
        );
    }

    #[test]
    fn custom_value_type_without_schema_returns_error() {
        let toml = r#"
[input]

[input.maps.Debug.actions.CustomJoint]
type = "PassThrough"
value = "HandJoint"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let result = config.build(&mut interner);
        assert!(
            matches!(result, Err(InputConfigError::UnknownValueType(_))),
            "expected UnknownValueType"
        );
    }

    #[test]
    fn from_asset_toml_registers_top_level_value_types() {
        let toml = r#"
[valueTypes.HandJoint]
fields = [
  { name = "Position", type = "Vector3" },
  { name = "Rotation", type = "Quaternion" },
]

[maps.XR.actions.LeftIndexTip]
type = "PassThrough"
value = "HandJoint"
"#;
        let config = InputConfig::from_asset_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();
        let schema = map_set
            .custom_value_schema(custom_value_type_id("HandJoint"))
            .expect("HandJoint schema should be registered");
        assert_eq!(schema.payload_size, 28);
        assert_eq!(schema.fields[0].offset, 0);
        assert_eq!(schema.fields[1].offset, 12);
    }

    #[test]
    fn unknown_custom_field_type_returns_error() {
        let toml = r#"
[input]

[valueTypes.HandJoint]
fields = [
  { name = "Value", type = "UnknownPayload" },
]

[input.maps.Debug.actions.CustomJoint]
type = "PassThrough"
value = "HandJoint"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let result = config.build(&mut interner);
        assert!(
            matches!(result, Err(InputConfigError::UnknownValueFieldType(_))),
            "expected UnknownValueFieldType"
        );
    }

    #[test]
    fn unknown_processor_returns_error() {
        let toml = r#"
[input]

[input.maps.Player.actions.Move]
type = "Vector2"

[[input.maps.Player.actions.Move.bindings]]
path = "Gamepad/LeftStick"
processors = ["Frobnicator(1.0)"]
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let result = config.build(&mut interner);
        assert!(
            matches!(result, Err(InputConfigError::ProcessorError(_))),
            "expected ProcessorError"
        );
    }

    #[test]
    fn parse_one_modifier_composite() {
        let toml = r#"
[input]

[input.maps.Editor.actions.Save]
type = "Button"

[[input.maps.Editor.actions.Save.bindings]]
composite = "OneModifier"

[input.maps.Editor.actions.Save.bindings.parts]
modifier = "Keyboard/LeftCtrl"
binding = "Keyboard/S"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();

        let map = map_set.maps.get("Editor").unwrap();
        let action_def = map.actions.get("Save").unwrap();
        let bindings = map.bindings.get(&action_def.action_id).unwrap();
        assert_eq!(bindings.len(), 1);
        match &bindings[0].source {
            BindingSource::Composite(CompositeBinding::OneModifier { modifier, binding }) => {
                assert_eq!(modifier, "Keyboard/LeftCtrl");
                assert_eq!(binding, "Keyboard/S");
            }
            other => panic!("expected OneModifier composite, got {other:?}"),
        }
    }

    #[test]
    fn parse_two_modifier_composite() {
        let toml = r#"
[input]

[input.maps.Editor.actions.SaveAs]
type = "Button"

[[input.maps.Editor.actions.SaveAs.bindings]]
composite = "TwoModifier"

[input.maps.Editor.actions.SaveAs.bindings.parts]
modifier1 = "Keyboard/LeftCtrl"
modifier2 = "Keyboard/LeftShift"
binding = "Keyboard/S"
"#;
        let config = InputConfig::from_toml(toml).unwrap();
        let mut interner = ControlPathInterner::new();
        let (map_set, _, _) = config.build(&mut interner).unwrap();

        let map = map_set.maps.get("Editor").unwrap();
        let action_def = map.actions.get("SaveAs").unwrap();
        let bindings = map.bindings.get(&action_def.action_id).unwrap();
        assert_eq!(bindings.len(), 1);
        match &bindings[0].source {
            BindingSource::Composite(CompositeBinding::TwoModifier {
                modifier1,
                modifier2,
                binding,
            }) => {
                assert_eq!(modifier1, "Keyboard/LeftCtrl");
                assert_eq!(modifier2, "Keyboard/LeftShift");
                assert_eq!(binding, "Keyboard/S");
            }
            other => panic!("expected TwoModifier composite, got {other:?}"),
        }
    }
}
