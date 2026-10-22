use super::*;
use acacia_app::{AuthoringSettingsProvider, SettingsProvider};
use acacia_binary::{Table, Value};
use acacia_ecs::World;

#[test]
fn from_value_table_captures_action_map_sub_table() {
    let toml_text = r#"
type = "InputSettings"
log_capacity = 64

[input]
log_capacity = 64

[input.maps.gameplay.actions.MoveUp]
type = "Button"

[[input.maps.gameplay.actions.MoveUp.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/W"
"#;
    let table = acacia_app::settings::decode_authored_settings_table(toml_text.as_bytes()).unwrap();
    let settings = InputSettings::from_settings_table(&table).unwrap();
    assert_eq!(settings.log_capacity, 64);
    let map = settings.action_map.as_ref().expect("action_map captured");
    assert!(map.contains_key("maps"), "captured [input] block has maps");
}

#[test]
fn prepared_apply_merges_top_level_provider_fields_into_input_config() {
    let toml_text = r#"
type = "InputSettings"
log_capacity = 64

[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true

[input.maps.Player.actions.Click]
type = "Button"

[[input.maps.Player.actions.Click.bindings]]
scheme = "KeyboardMouse"
path = "Mouse/LeftButton"
"#;
    let table = acacia_app::settings::decode_authored_settings_table(toml_text.as_bytes()).unwrap();
    let settings = InputSettings::from_settings_table(&table).unwrap();

    let mut world = World::new();
    let mut input = plugin::InputResource::new();
    input.set_provider(Box::new(
        crate::provider::MockProvider::with_keyboard_and_mouse(),
    ));
    world.insert_resource(input);

    let apply = settings.prepare_apply(&world).unwrap();
    apply(&mut world);

    let resource = world
        .get_resource::<plugin::InputResource>()
        .expect("InputResource present");
    assert_eq!(
        resource.action_maps.active_scheme.as_deref(),
        Some("KeyboardMouse")
    );
    assert!(
        resource.action_maps.maps.contains_key("Player"),
        "Player action map loaded"
    );
}

/// Mirror of the action-map block in
/// `acacia-flare/settings/project/input.acaciadata`. Verifies that the
/// settings path resolves `MoveUp` to W + ArrowUp through the runtime
/// `InputResource`.
const FLARE_INPUT_TOML: &str = r#"
type = "InputSettings"
log_capacity = 120

[input]
log_capacity = 120

[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true

[input.maps.gameplay.actions.MoveUp]
type = "Button"

[[input.maps.gameplay.actions.MoveUp.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/W"

[[input.maps.gameplay.actions.MoveUp.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/ArrowUp"
"#;

#[test]
fn prepared_apply_merges_action_map_into_input_resource() {
    let table =
        acacia_app::settings::decode_authored_settings_table(FLARE_INPUT_TOML.as_bytes()).unwrap();
    let settings = InputSettings::from_settings_table(&table).unwrap();

    let mut world = World::new();
    world.insert_resource(plugin::InputResource::new());

    let apply = settings.prepare_apply(&world).unwrap();
    apply(&mut world);

    let resource = world
        .get_resource::<plugin::InputResource>()
        .expect("InputResource present");
    let gameplay = resource
        .action_maps
        .maps
        .get("gameplay")
        .expect("gameplay action map was merged in");
    let move_up = gameplay
        .actions
        .get("MoveUp")
        .expect("MoveUp action present");
    let bindings = gameplay
        .bindings
        .get(&move_up.action_id)
        .expect("MoveUp has bindings");

    let paths: Vec<&str> = bindings
        .iter()
        .filter_map(|b| match &b.source {
            crate::mapping::BindingSource::Simple { path } => Some(path.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        paths.contains(&"Keyboard/W"),
        "expected Keyboard/W bound to MoveUp, got {paths:?}"
    );
    assert!(
        paths.contains(&"Keyboard/ArrowUp"),
        "expected Keyboard/ArrowUp bound to MoveUp, got {paths:?}"
    );
}

/// `from_value` must yield the same `InputConfig` as the text
/// `from_toml` path for an `[input]`-wrapped document, so `prepare_apply`
/// can skip the TOML serialize/parse round-trip.
#[test]
fn from_value_matches_from_toml_text() {
    let text = r#"
[input]
log_capacity = 64

[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true

[input.maps.gameplay.actions.MoveUp]
type = "Button"

[[input.maps.gameplay.actions.MoveUp.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/W"
"#;
    let via_text = crate::config::InputConfig::from_toml(text).unwrap();
    let table = acacia_app::settings::decode_authored_settings_table(text.as_bytes()).unwrap();
    let via_value = crate::config::InputConfig::from_value(Value::Table(table)).unwrap();

    assert_eq!(via_text.log_capacity, via_value.log_capacity);
    assert_eq!(via_text.simulate_touch, via_value.simulate_touch);

    let mut text_maps: Vec<&String> = via_text.maps.keys().collect();
    let mut value_maps: Vec<&String> = via_value.maps.keys().collect();
    text_maps.sort();
    value_maps.sort();
    assert_eq!(text_maps, value_maps);

    assert_eq!(
        via_text
            .schemes
            .iter()
            .map(|scheme| &scheme.name)
            .collect::<Vec<_>>(),
        via_value
            .schemes
            .iter()
            .map(|scheme| &scheme.name)
            .collect::<Vec<_>>()
    );
}

#[test]
fn present_provider_fields_require_their_declared_types_and_ranges() {
    let mut wrong_type = Table::new();
    wrong_type.insert("default_scheme".to_string(), Value::Integer(1));
    assert!(InputSettings::from_value_table(&wrong_type).is_err());

    let mut negative = Table::new();
    negative.insert("log_capacity".to_string(), Value::Integer(-1));
    assert!(InputSettings::from_value_table(&negative).is_err());

    let mut zero = Table::new();
    zero.insert("log_capacity".to_string(), Value::Integer(0));
    assert!(InputSettings::from_value_table(&zero).is_err());

    let mut wrong_map_type = Table::new();
    wrong_map_type.insert("input".to_string(), Value::String("map".to_string()));
    assert!(InputSettings::from_value_table(&wrong_map_type).is_err());
}

#[test]
fn action_map_requires_input_resource_before_world_mutation() {
    let mut input = Table::new();
    input.insert("maps".to_string(), Value::Table(Table::new()));
    let settings = InputSettings {
        action_map: Some(input),
        ..InputSettings::default()
    };
    let original = InputSettings {
        log_capacity: 77,
        ..InputSettings::default()
    };
    let mut world = World::new();
    world.insert_resource(original.clone());

    let error = settings
        .prepare_apply(&world)
        .err()
        .expect("missing InputResource must reject the settings");

    assert!(error.to_string().contains("InputResource is not installed"));
    assert_eq!(&*world.resource::<InputSettings>(), &original);
}

#[test]
fn programmatic_invalid_settings_are_rejected_before_world_mutation() {
    let settings = InputSettings {
        log_capacity: 0,
        action_map: None,
        ..InputSettings::default()
    };
    let original = InputSettings::default();
    let mut world = World::new();
    world.insert_resource(original.clone());

    assert!(settings.prepare_apply(&world).is_err());
    assert_eq!(&*world.resource::<InputSettings>(), &original);
}

#[test]
fn invalid_action_map_does_not_mutate_input_resource() {
    let table: Table = toml::from_str(
        r#"
[input.maps.gameplay.actions.Move]
type = "Unknown"
"#,
    )
    .unwrap();
    let settings = InputSettings::from_settings_table(&table).unwrap();
    let mut world = World::new();
    world.insert_resource(plugin::InputResource::new());

    let error = settings
        .prepare_apply(&world)
        .err()
        .expect("invalid action map must reject the settings");

    assert!(error.to_string().contains("unknown action type"));
    let resource = world.resource::<plugin::InputResource>();
    assert!(resource.interner.is_empty());
    assert!(resource.action_maps.maps.is_empty());
}

#[test]
fn typed_settings_round_trip_preserves_project_scheme_order() {
    let source = b"[input.schemes.Zulu]\nrequires=[\"Gamepad\"]\ndefault=true\n[input.schemes.Alpha]\nrequires=[\"Keyboard\",\"Mouse\"]\n";
    let root = acacia_app::settings::decode_authored_settings_table(source).unwrap();
    let settings = InputSettings::from_settings_table(&root).unwrap();
    let round_trip = settings.to_value_table().unwrap();
    assert_eq!(
        acacia_app::settings::settings_table_key_order(&round_trip, &["input", "schemes"]).unwrap(),
        ["Zulu", "Alpha"]
    );
}
