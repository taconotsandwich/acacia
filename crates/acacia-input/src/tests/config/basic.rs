use super::*;

const MINIMAL_TOML: &str = r#"
[input]
"#;

const FULL_PROJECT_TOML: &str = r#"
[input]
log_capacity = 120

[input.schemes]
KeyboardMouse = { requires = ["Keyboard", "Mouse"], default = true }
Gamepad = { requires = ["Gamepad"] }

[input.accessibility.overrides.Gameplay.Jump]
mode = "Toggle"
"#;
const FULL_ASSET_TOML: &str = r#"
[maps.Gameplay.actions.Move]
type = "Vector2"

[maps.Gameplay.actions.Jump]
type = "Button"

[maps.Gameplay.actions.Fire]
type = "Button"

[[maps.Gameplay.actions.Move.bindings]]
scheme = "KeyboardMouse"
composite = "Directions"
parts = { up = "Keyboard/KeyW", down = "Keyboard/KeyS", left = "Keyboard/KeyA", right = "Keyboard/KeyD" }

[[maps.Gameplay.actions.Move.bindings]]
scheme = "Gamepad"
path = "Gamepad/LeftStick"
processors = ["Deadzone(0.15)", "Clamp(1.0)"]

[[maps.Gameplay.actions.Jump.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/Space"

[[maps.Gameplay.actions.Jump.bindings]]
scheme = "Gamepad"
path = "Gamepad/South"
"#;

#[test]
fn parse_minimal_toml_succeeds() {
    let config = InputConfig::from_toml(MINIMAL_TOML).unwrap();
    assert!(config.log_capacity.is_none());
    assert!(config.maps.is_empty());
    assert!(config.schemes.is_empty());
}

#[test]
fn parse_project_and_asset_metadata_from_their_own_documents() {
    let project = InputConfig::from_toml(FULL_PROJECT_TOML).unwrap();
    assert_eq!(project.log_capacity, Some(120));
    assert!(project.maps.is_empty());
    assert!(
        project
            .schemes
            .iter()
            .any(|scheme| scheme.name == "KeyboardMouse" && scheme.default)
    );
    assert!(
        project
            .schemes
            .iter()
            .any(|scheme| scheme.name == "Gamepad")
    );
    let asset = InputConfig::from_asset_toml(FULL_ASSET_TOML).unwrap();
    assert!(asset.maps.contains_key("Gameplay"));
    assert!(asset.schemes.is_empty());
}

#[test]
fn parse_directions_composite_binding() {
    let toml = r#"
[maps.Player.actions.Move]
type = "Vector2"

[[maps.Player.actions.Move.bindings]]
scheme = "KeyboardMouse"
composite = "Directions"
parts = { up = "Keyboard/KeyW", down = "Keyboard/KeyS", left = "Keyboard/KeyA", right = "Keyboard/KeyD" }
"#;
    let config = InputConfig::from_asset_toml(toml).unwrap();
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
[maps.Player.actions.Lean]
type = "Axis"

[[maps.Player.actions.Lean.bindings]]
composite = "TwoKey"

[maps.Player.actions.Lean.bindings.parts]
negative = "Keyboard/KeyQ"
positive = "Keyboard/KeyE"
"#;
    let config = InputConfig::from_asset_toml(toml).unwrap();
    let mut interner = ControlPathInterner::new();
    let (map_set, _, _) = config.build(&mut interner).unwrap();

    let map = map_set.maps.get("Player").unwrap();
    let action_def = map.actions.get("Lean").unwrap();
    let bindings = map.bindings.get(&action_def.action_id).unwrap();
    assert_eq!(bindings.len(), 1);
    match &bindings[0].source {
        BindingSource::Composite(CompositeBinding::TwoKey { negative, positive }) => {
            assert_eq!(negative, "Keyboard/KeyQ");
            assert_eq!(positive, "Keyboard/KeyE");
        }
        other => panic!("expected TwoKey composite, got {other:?}"),
    }
}

#[test]
fn parse_accessibility_overrides_against_loaded_asset_actions() {
    let project = InputConfig::from_toml(FULL_PROJECT_TOML).unwrap();
    let asset = InputConfig::from_asset_toml(FULL_ASSET_TOML).unwrap();
    let mut input = crate::InputResource::with_config(&project).unwrap();
    let prepared = input.prepare_asset_maps("gameplay", &asset).unwrap();
    input.apply_prepared_asset_maps(prepared);
    let action = input.action_maps.action_id("Gameplay/Jump").unwrap();
    assert_eq!(
        input.primary().accessibility.get_mode(action),
        AccessibilityMode::Toggle
    );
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
[maps.Player.actions.Fly]
type = "FlyingPig"
"#;
    let config = InputConfig::from_asset_toml(toml).unwrap();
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
[maps.Player.actions.Move]
type = "Vector2"

[[maps.Player.actions.Move.bindings]]
composite = "Frobnicator"
"#;
    let config = InputConfig::from_asset_toml(toml).unwrap();
    let mut interner = ControlPathInterner::new();
    let result = config.build(&mut interner);
    assert!(
        matches!(result, Err(InputConfigError::UnknownComposite(_))),
        "expected UnknownComposite error"
    );
}

#[test]
fn build_produces_correct_action_map_set_with_action_ids() {
    let config = InputConfig::from_asset_toml(FULL_ASSET_TOML).unwrap();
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
[maps.Player.actions.Aim]
type = "Vector2"

[[maps.Player.actions.Aim.bindings]]
path = "Gamepad/RightStick"
processors = ["Deadzone(0.15)", "Clamp(1.0)"]
"#;
    let config = InputConfig::from_asset_toml(toml).unwrap();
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
    let config = InputConfig::from_toml(FULL_PROJECT_TOML).unwrap();
    let mut interner = ControlPathInterner::new();
    let (map_set, _, _) = config.build(&mut interner).unwrap();
    assert!(
        map_set
            .schemes
            .iter()
            .any(|scheme| scheme.name == "KeyboardMouse" && scheme.default)
    );
}

#[test]
fn schemes_built_correctly() {
    let config = InputConfig::from_toml(FULL_PROJECT_TOML).unwrap();
    let mut interner = ControlPathInterner::new();
    let (map_set, _, _) = config.build(&mut interner).unwrap();

    let km = map_set
        .schemes
        .iter()
        .find(|s| s.name == "KeyboardMouse")
        .expect("KeyboardMouse scheme expected");
    assert!(km.requires.iter().any(|i: &String| i == "Keyboard"));
    assert!(km.requires.iter().any(|i: &String| i == "Mouse"));

    let gp = map_set
        .schemes
        .iter()
        .find(|s| s.name == "Gamepad")
        .expect("Gamepad scheme expected");
    assert!(gp.requires.iter().any(|i: &String| i == "Gamepad"));
}

#[test]
fn binding_with_neither_path_nor_composite_returns_error() {
    let toml = r#"
[maps.Player.actions.Jump]
type = "Button"

[[maps.Player.actions.Jump.bindings]]
scheme = "KeyboardMouse"
"#;
    let config = InputConfig::from_asset_toml(toml).unwrap();
    let mut interner = ControlPathInterner::new();
    let result = config.build(&mut interner);
    assert!(
        matches!(result, Err(InputConfigError::EmptyBinding)),
        "expected EmptyBinding error"
    );
}

#[test]
fn binding_with_path_and_usage_is_a_config_error() {
    let toml = r#"
[maps.Menu.actions.Confirm]
type = "Button"

[[maps.Menu.actions.Confirm.bindings]]
path = "Gamepad/South"
usage = "Submit"
"#;
    let config = InputConfig::from_asset_toml(toml).unwrap();
    let mut interner = ControlPathInterner::new();
    let error = config
        .build(&mut interner)
        .err()
        .map(|error| error.to_string());
    assert_eq!(
        error.as_deref(),
        Some("binding has more than one of path, usage and composite")
    );
}

#[test]
fn parse_passthrough_action_type() {
    let toml = r#"
[maps.Debug.actions.AnyInput]
type = "PassThrough"

[[maps.Debug.actions.AnyInput.bindings]]
path = "Keyboard/Space"

[[maps.Debug.actions.AnyInput.bindings]]
path = "Keyboard/KeyW"
"#;
    let config = InputConfig::from_asset_toml(toml).unwrap();
    let mut interner = ControlPathInterner::new();
    let (map_set, _, _) = config.build(&mut interner).unwrap();

    let map = map_set.maps.get("Debug").unwrap();
    let action_def = map.actions.get("AnyInput").unwrap();
    assert_eq!(action_def.action_type, ActionType::PassThrough);
    assert_eq!(action_def.value_type, ActionValueType::None);
}
