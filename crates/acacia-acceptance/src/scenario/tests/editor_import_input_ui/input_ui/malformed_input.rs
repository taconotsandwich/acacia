use acacia_input::{
    config::InputConfig,
    provider::{MockProvider, RawInputEvent},
    types::{custom_value_type_id, ActionValue},
    ActionId, DeviceId, InputContextDescriptor, InputResource,
};

use super::contained::{require_contained_helper_passes, require_helper_marker};

const HELPER_ENV: &str = "ACACIA_ACCEPTANCE_MALFORMED_INPUT_HELPER";
const HELPER_TEST: &str = "scenario::tests::editor_import_input_ui::input_ui::malformed_input::\
                           malformed_custom_input_subprocess_helper";
const CUSTOM_CONFIG: &str = r#"
[input]

[valueTypes.HandJoint]
fields = [
  { name = "B0", type = "Button" },
  { name = "B1", type = "Button" },
  { name = "B2", type = "Button" },
  { name = "B3", type = "Button" },
]

[input.maps.Debug.actions.Hand]
type = "PassThrough"
value = "HandJoint"

[[input.maps.Debug.actions.Hand.bindings]]
path = "XRController/Left/Joint"
"#;

#[derive(Debug, PartialEq, Eq)]
struct InputProjection {
    frame: u64,
    snapshot_count: usize,
    action_actuated: bool,
    pending_action_events: usize,
    known_devices: usize,
}

#[test]
fn malformed_custom_input_requires_typed_rejection_and_atomic_frame_state() {
    require_contained_helper_passes(
        HELPER_TEST,
        HELPER_ENV,
        "malformed custom input typed rejection",
    );
}

#[test]
#[ignore = "subprocess helper"]
fn malformed_custom_input_subprocess_helper() {
    require_helper_marker(HELPER_ENV);
    expose_current_silent_filter_and_frame_advance();
}

fn expose_current_silent_filter_and_frame_advance() {
    let config = InputConfig::from_toml(CUSTOM_CONFIG).expect("reviewed custom map must parse");
    let mut input =
        InputResource::with_config(&config).expect("reviewed custom map must build publicly");
    input.context_stack.push(InputContextDescriptor {
        name: "Debug".to_owned(),
        priority: 0,
        maps: vec!["Debug".to_owned()],
        consume_all: false,
        modal: false,
    });
    let action = ActionId(
        input
            .interner
            .lookup("Debug/Hand")
            .expect("reviewed custom action must be interned"),
    );
    let type_id = custom_value_type_id("HandJoint");
    let valid_schema_hash = input.action_maps.custom_value_schema_hash(type_id);
    let mut provider = MockProvider::new();
    provider.enqueue(RawInputEvent {
        device_id: DeviceId(7),
        control_path: "XRController/Left/Joint".to_owned(),
        value: ActionValue::custom(type_id, valid_schema_hash.wrapping_add(1), [1, 2, 3, 4]),
    });
    input.set_provider(Box::new(provider));

    let before = project(&input, action);
    input.poll_tick();
    let after = project(&input, action);

    assert!(!after.action_actuated, "malformed input must not actuate");
    assert_eq!(
        after.pending_action_events, 0,
        "malformed input must not publish an action event"
    );
    assert_eq!(
        after.known_devices, before.known_devices,
        "malformed input must not alter the device projection"
    );
    assert_eq!(
        after, before,
        "the public boundary currently returns `()` after silently filtering the malformed \
         payload and advances frame/snapshot state instead of returning a typed error"
    );
}

fn project(input: &InputResource, action: ActionId) -> InputProjection {
    InputProjection {
        frame: input.frame,
        snapshot_count: input.snapshot_history.len(),
        action_actuated: input.intent_log.current_value(action, None).as_bool(),
        pending_action_events: input.pending_action_events.len(),
        known_devices: input.known_device_ids.len(),
    }
}
