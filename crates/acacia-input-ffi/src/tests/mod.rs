use acacia_ecs::world::World;
use acacia_input::{
    ActionId, ActionPhase, ActionValue, ControlPathInterner, DeviceId, InputResource,
    QueuedInputEvent, RawInputEvent,
};

use crate::ffi_types::FfiActionEvent;
use crate::ffi_types::FfiActionPhase;
use crate::ffi_types::FfiControlValue;
use crate::ffi_types::FfiIntentEntry;
use acacia_scripting_core::abi::Out;
use acacia_scripting_core::ffi::world_ptr::enter_world;
use acacia_scripting_core::{FfiBool, FfiVec2, StatusCode};

use super::*;

#[test]
fn every_input_export_is_registered() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let missing = acacia_scripting_core::domain_ffi::unregistered_domain_ffi_exports(
        &source,
        &crate::DOMAIN_FFI_EXPORTS,
    )
    .unwrap();
    assert!(
        missing.is_empty(),
        "unregistered input exports: {missing:?}"
    );
}

fn setup_world_with_input() -> World {
    let mut world = World::new();
    world.insert_resource(InputResource::new());
    world
}

/// The config an input asset authored as `source` loads as: the TOML baked to
/// the binary bytes an import writes, then decoded the way a data load does.
fn input_asset(source: &str) -> acacia_input::config::InputConfig {
    let table = toml::from_str::<acacia_binary::Table>(source).expect("test source parses");
    let bytes = acacia_binary::binary_value::encode_table(&table).unwrap();
    crate::data_asset::input_config_from_binary(&bytes).unwrap()
}

fn setup_world_with_typed_action(action_name: &str, action_type: &str) -> (World, u64) {
    setup_world_with_typed_value_action(action_name, action_type, None)
}

fn setup_world_with_typed_value_action(
    action_name: &str,
    action_type: &str,
    value_type: Option<&str>,
) -> (World, u64) {
    let value_line = value_type
        .map(|value| format!("value = \"{value}\""))
        .unwrap_or_default();
    let schema_lines = value_type
        .and_then(
            |value| match acacia_input::ActionValueType::from_editor_name(value) {
                acacia_input::ActionValueType::Custom(_) => Some(format!(
                    r#"[valueTypes.{value}]
fields = [
  {{ name = "B0", type = "Button" }},
  {{ name = "B1", type = "Button" }},
  {{ name = "B2", type = "Button" }},
  {{ name = "B3", type = "Button" }},
]
"#
                )),
                _ => None,
            },
        )
        .unwrap_or_default();
    let toml_str = format!(
        r#"

{schema_lines}
[maps.Test.actions.{action_name}]
type = "{action_type}"
{value_line}
[[maps.Test.actions.{action_name}.bindings]]
path = "Keyboard/Space"
"#
    );
    let config = input_asset(&toml_str);
    let mut res = InputResource::new();
    let prepared = res.prepare_asset_maps("fixture", &config).unwrap();
    res.apply_prepared_asset_maps(prepared);
    let action_path = format!("Test/{action_name}");
    let action_id = res.action_maps.action_id(&action_path).unwrap().0;
    let mut world = World::new();
    world.insert_resource(res);
    (world, action_id)
}

fn setup_world_with_zero_byte_custom_value_action(
    action_name: &str,
    value_name: &str,
) -> (World, u64) {
    let toml_str = format!(
        r#"

[valueTypes.{value_name}]
fields = []
[maps.Test.actions.{action_name}]
type = "PassThrough"
value = "{value_name}"
[[maps.Test.actions.{action_name}.bindings]]
path = "Keyboard/Space"
"#
    );
    let config = input_asset(&toml_str);
    let mut res = InputResource::new();
    let prepared = res.prepare_asset_maps("fixture", &config).unwrap();
    res.apply_prepared_asset_maps(prepared);
    let action_path = format!("Test/{action_name}");
    let action_id = res.action_maps.action_id(&action_path).unwrap().0;
    let mut world = World::new();
    world.insert_resource(res);
    (world, action_id)
}

fn register_four_byte_custom_schema(input: &mut InputResource, name: &str) {
    let type_id = acacia_input::custom_value_type_id(name);
    input.action_maps.value_schemas.insert(
        type_id,
        acacia_input::CustomValueSchema {
            name: name.to_string(),
            type_id,
            schema_hash: acacia_input::custom_value_schema_hash(
                name,
                [
                    ("B0", "bool"),
                    ("B1", "bool"),
                    ("B2", "bool"),
                    ("B3", "bool"),
                ],
            ),
            payload_size: 4,
            actuation: acacia_input::CustomValueActuation::PayloadNonEmpty,
            fields: vec![
                acacia_input::CustomValueFieldSchema {
                    name: "B0".to_string(),
                    field_type: "bool".to_string(),
                    offset: 0,
                    size: 1,
                },
                acacia_input::CustomValueFieldSchema {
                    name: "B1".to_string(),
                    field_type: "bool".to_string(),
                    offset: 1,
                    size: 1,
                },
                acacia_input::CustomValueFieldSchema {
                    name: "B2".to_string(),
                    field_type: "bool".to_string(),
                    offset: 2,
                    size: 1,
                },
                acacia_input::CustomValueFieldSchema {
                    name: "B3".to_string(),
                    field_type: "bool".to_string(),
                    offset: 3,
                    size: 1,
                },
            ],
        },
    );
}

fn register_zero_byte_custom_schema(input: &mut InputResource, name: &str) {
    let type_id = acacia_input::custom_value_type_id(name);
    input.action_maps.value_schemas.insert(
        type_id,
        acacia_input::CustomValueSchema {
            name: name.to_string(),
            type_id,
            schema_hash: acacia_input::custom_value_schema_hash(
                name,
                std::iter::empty::<(&str, &str)>(),
            ),
            payload_size: 0,
            actuation: acacia_input::CustomValueActuation::PayloadNonEmpty,
            fields: Vec::new(),
        },
    );
}

fn setup_world_with_action(action_name: &str) -> (World, u64) {
    setup_world_with_typed_action(action_name, "Button")
}

struct StaticProvider {
    devices: Vec<acacia_input::provider::DeviceInfo>,
}

impl acacia_input::InputProvider for StaticProvider {
    fn poll(
        &mut self,
        _events: &mut Vec<RawInputEvent>,
        _text_events: &mut Vec<acacia_input::raw::TextInputEvent>,
        _controls: &mut ControlPathInterner,
    ) {
    }

    fn devices(&self) -> &[acacia_input::provider::DeviceInfo] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: DeviceId, _low: f32, _high: f32, _duration_secs: f32) {}

    fn stop_haptics(&mut self, _device_id: DeviceId) {}
}

// --- find_action ---

include!("actions.rs");
include!("devices.rs");
include!("contexts.rs");
include!("schemes.rs");

include!("events.rs");

include!("identities.rs");

include!("users.rs");

include!("fixed.rs");

include!("platform_users.rs");

mod availability;

mod text_sessions;

mod device_events;

mod binding_events;

mod providers;

mod buffers;

mod data_assets;
mod schedule;
