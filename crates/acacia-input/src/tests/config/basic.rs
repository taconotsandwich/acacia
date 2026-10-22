use super::*;

const MINIMAL_TOML: &str = r#"
[input]
"#;

const FULL_TOML: &str = r#"
[input]
log_capacity = 120

[input.schemes]
KeyboardMouse = { requires = ["Keyboard", "Mouse"], default = true }
Gamepad = { requires = ["Gamepad"] }

[input.maps.Gameplay.actions.Move]
type = "Vector2"

[input.maps.Gameplay.actions.Jump]
type = "Button"

[input.maps.Gameplay.actions.Fire]
type = "Button"

[[input.maps.Gameplay.actions.Move.bindings]]
scheme = "KeyboardMouse"
composite = "Directions"
parts = { up = "Keyboard/W", down = "Keyboard/S", left = "Keyboard/A", right = "Keyboard/D" }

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
    assert!(config.maps.is_empty());
    assert!(config.schemes.is_empty());
}

#[test]
fn parse_full_toml_succeeds() {
    let config = InputConfig::from_toml(FULL_TOML).unwrap();
    assert_eq!(config.log_capacity, Some(120));
    assert!(config
        .schemes
        .iter()
        .any(|scheme| scheme.name == "KeyboardMouse" && scheme.default));
    assert!(config.maps.contains_key("Gameplay"));
    assert!(config
        .schemes
        .iter()
        .any(|scheme| scheme.name == "KeyboardMouse"));
    assert!(config.schemes.iter().any(|scheme| scheme.name == "Gamepad"));
}

#[test]
fn parse_directions_composite_binding() {
    let toml = r#"
[input]

[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true

[input.maps.Player.actions.Move]
type = "Vector2"

[[input.maps.Player.actions.Move.bindings]]
scheme = "KeyboardMouse"
composite = "Directions"
parts = { up = "Keyboard/W", down = "Keyboard/S", left = "Keyboard/A", right = "Keyboard/D" }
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
            BindingSource::Composite(CompositeBinding::Directions { .. })
        ),
        "expected Directions composite"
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
    let (map_set, accessibility, _) = config.build(&mut interner).unwrap();

    let jump_path = "Gameplay/Jump";
    let action_id = map_set
        .action_id(jump_path)
        .expect("Jump action should exist");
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

    assert_eq!(move_def.key, "Gameplay/Move");
    assert_eq!(move_def.action_id, ActionId::from_key("Gameplay/Move"));
    assert_eq!(map.map_id, crate::MapId::from_key("Gameplay"));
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
fn project_schemes_retain_their_default_flag() {
    let config = InputConfig::from_toml(FULL_TOML).unwrap();
    let mut interner = ControlPathInterner::new();
    let (map_set, _, _) = config.build(&mut interner).unwrap();
    assert!(map_set
        .schemes
        .iter()
        .any(|scheme| scheme.name == "KeyboardMouse" && scheme.default));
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
    assert!(km.requires.contains(&"Keyboard".to_string()));
    assert!(km.requires.contains(&"Mouse".to_string()));

    let gp = map_set
        .schemes
        .iter()
        .find(|s| s.name == "Gamepad")
        .expect("Gamepad scheme expected");
    assert!(gp.requires.contains(&"Gamepad".to_string()));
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
