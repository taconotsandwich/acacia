use super::*;
use acacia_app::{AuthoringSettingsProvider, SettingsProvider};
use acacia_binary::{Table, Value};
use acacia_ecs::World;

pub(crate) fn resource_from_asset(
    config: &crate::config::InputConfig,
) -> Result<plugin::InputState, crate::config::InputConfigError> {
    let mut input = plugin::InputState::new();
    let prepared = input.prepare_asset_maps("fixture", config)?;
    input.apply_prepared_asset_maps(prepared);
    Ok(input)
}

const PROJECT: &str = r#"
type = "acacia.input.inputsettings"
log_capacity = 64
[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true
"#;

const ASSET: &str = r#"
type = "acacia.input.inputactionmap"
[maps.gameplay.actions.MoveUp]
type = "Button"
[[maps.gameplay.actions.MoveUp.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/KeyW"
[[maps.gameplay.actions.MoveUp.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/ArrowUp"
"#;

fn settings_from_source(source: &str) -> InputSettings {
    let table = acacia_app::settings::decode_authored_settings_table(source.as_bytes()).unwrap();
    InputSettings::from_settings_table(&table).unwrap()
}

#[test]
fn from_value_table_captures_project_metadata_without_maps() {
    let settings = settings_from_source(PROJECT);
    assert_eq!(settings.log_capacity(), 64);
    let metadata = settings.action_map.as_ref().unwrap();
    assert!(metadata.contains_key("schemes"));
    assert!(!metadata.contains_key("maps"));
}

#[test]
fn prepared_apply_merges_top_level_provider_fields_into_input_config() {
    let settings = settings_from_source(PROJECT);
    let mut world = World::new();
    let mut input = plugin::InputState::new();
    input.set_provider(Box::new(crate::provider::MockProvider::with_keyboard_and_mouse()));
    world.insert_resource(input.into_input());
    settings.prepare_apply(&world).unwrap()(&mut world);
    let input_res = world.resource::<plugin::Input>();
    let input = plugin::InputState::of(&input_res);
    assert_eq!(input.primary().active_scheme.as_deref(), Some("KeyboardMouse"));
    assert!(input.action_maps.maps.is_empty());
    assert_eq!(world.resource::<InputSettings>().log_capacity(), 64);
}

#[test]
fn input_value_types_reach_the_runtime_config() {
    let settings = settings_from_source(
        "type = \"acacia.input.inputsettings\"\n[input.valueTypes.Marker]\nactuation = \"presence\"\n",
    );
    let mut world = World::new();
    world.insert_resource(plugin::Input::new());
    settings.prepare_apply(&world).unwrap()(&mut world);
    let input_res = world.resource::<plugin::Input>();
    let input = plugin::InputState::of(&input_res);
    let marker = input
        .action_maps
        .custom_value_schema(crate::types::custom_value_type_id("Marker"))
        .expect("[input.valueTypes] reaches the runtime config");
    assert!(marker.value([]).as_bool());
}

#[test]
fn root_value_types_are_an_unknown_settings_field() {
    let table = acacia_app::settings::decode_authored_settings_table(
        b"type = \"acacia.input.inputsettings\"\n[valueTypes.Marker]\nactuation = \"presence\"\n",
    )
    .unwrap();
    let error = InputSettings::from_settings_table(&table)
        .expect_err("value types are declared under [input.valueTypes]")
        .to_string();
    assert!(error.contains("unknown field `valueTypes`"), "{error}");
}

#[test]
fn prepared_apply_preserves_asset_maps_and_their_bindings() {
    let settings = settings_from_source(PROJECT);
    let mut world = World::new();
    world.insert_resource(plugin::Input::new());
    settings.clone().prepare_apply(&world).unwrap()(&mut world);
    let asset = crate::config::InputConfig::from_asset_toml(ASSET).unwrap();
    {
        let mut input = world.resource_mut::<plugin::Input>();
        let input = plugin::InputState::of_mut(&mut input);
        let prepared = input.prepare_asset_maps("movement", &asset).unwrap();
        input.apply_prepared_asset_maps(prepared);
    }
    settings.prepare_apply(&world).unwrap()(&mut world);
    let input_res = world.resource::<plugin::Input>();
    let input = plugin::InputState::of(&input_res);
    let map = &input.action_maps.maps["gameplay"];
    let action = &map.actions["MoveUp"];
    let paths = map.bindings[&action.action_id]
        .iter()
        .filter_map(|binding| match &binding.source {
            crate::mapping::BindingSource::Simple { path } => Some(path.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(paths.contains(&"Keyboard/KeyW"));
    assert!(paths.contains(&"Keyboard/ArrowUp"));
}

#[test]
fn from_value_matches_from_toml_text() {
    let text = crate::config::InputConfig::from_toml(PROJECT).unwrap();
    let root = acacia_app::settings::decode_authored_settings_table(PROJECT.as_bytes()).unwrap();
    let binary = crate::config::InputConfig::from_value(Value::Table(root)).unwrap();
    assert_eq!(text.log_capacity, binary.log_capacity);
    assert_eq!(text.simulate_touch, binary.simulate_touch);
    assert!(text.maps.is_empty());
    assert!(binary.maps.is_empty());
    assert_eq!(
        text.schemes.iter().map(|scheme| &scheme.name).collect::<Vec<_>>(),
        binary.schemes.iter().map(|scheme| &scheme.name).collect::<Vec<_>>()
    );
}

#[test]
fn present_provider_fields_require_their_declared_types_and_ranges() {
    for capacity in [-1, 0] {
        let wrong = Table::from([("log_capacity".into(), Value::Integer(capacity))]);
        assert!(InputSettings::from_value_table(&wrong).is_err());
    }
    let wrong = Table::from([("input".into(), Value::String("map".into()))]);
    assert!(InputSettings::from_value_table(&wrong).is_err());
}

#[test]
fn programmatic_maps_are_rejected_before_world_mutation() {
    let metadata = Table::from([("maps".into(), Value::Table(Table::new()))]);
    let mut settings = InputSettings::default();
    settings.action_map = Some(metadata);
    let original = InputSettings::default().with_log_capacity(77);
    let mut world = World::new();
    world.insert_resource(original.clone());
    let error = settings
        .prepare_apply(&world)
        .err()
        .expect("project maps must be rejected");
    assert!(error.to_string().contains("unknown field `maps`"), "{error}");
    assert_eq!(&*world.resource::<InputSettings>(), &original);
}

#[test]
fn project_metadata_requires_input_resource_before_world_mutation() {
    let settings = settings_from_source(PROJECT);
    let original = InputSettings::default();
    let mut world = World::new();
    world.insert_resource(original.clone());
    let error = settings.prepare_apply(&world).err().expect("Input is required");
    assert!(error.to_string().contains("Input is not installed"));
    assert_eq!(&*world.resource::<InputSettings>(), &original);
}

#[test]
fn programmatic_invalid_settings_are_rejected_before_world_mutation() {
    let settings = InputSettings::default().with_log_capacity(0);
    let original = InputSettings::default();
    let mut world = World::new();
    world.insert_resource(original.clone());
    assert!(settings.prepare_apply(&world).is_err());
    assert_eq!(&*world.resource::<InputSettings>(), &original);
}

#[test]
fn invalid_input_asset_does_not_mutate_input_resource() {
    let asset =
        crate::config::InputConfig::from_asset_toml("[maps.gameplay.actions.Move]\ntype = \"Unknown\"").unwrap();
    let input = plugin::InputState::new();
    let error = input
        .prepare_asset_maps("invalid", &asset)
        .err()
        .expect("invalid action type");
    assert!(
        matches!(error, crate::config::InputConfigError::UnknownActionType(ref kind) if kind == "Unknown"),
        "{error}"
    );
    assert!(input.interner.is_empty());
    assert!(input.action_maps.maps.is_empty());
}

#[test]
fn typed_settings_round_trip_preserves_project_scheme_order() {
    let settings = settings_from_source(
        "[input.schemes.Zulu]\nrequires=[\"Gamepad\"]\ndefault=true\n[input.schemes.Alpha]\nrequires=[\"Keyboard\",\"Mouse\"]\n",
    );
    let round_trip = settings.to_value_table().unwrap();
    assert_eq!(
        acacia_app::settings::settings_table_key_order(&round_trip, &["input", "schemes"]).unwrap(),
        ["Zulu", "Alpha"]
    );
}
