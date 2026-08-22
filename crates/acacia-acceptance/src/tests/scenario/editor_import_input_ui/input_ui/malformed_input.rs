use acacia_input::{
    config::InputConfig,
    provider::{MockProvider, RawInputEvent},
    types::{custom_value_type_id, ActionValue},
    DeviceId, InputContextDescriptor, InputPollError, InputResource, InputValueLocation,
};

use super::contained::{require_contained_helper_passes, require_helper_marker};
use crate::scenario::reviewed_input::{action_id, InputProjection, CUSTOM_CONFIG};

const HELPER_ENV: &str = "ACACIA_ACCEPTANCE_MALFORMED_INPUT_HELPER";
const HELPER_TEST: &str = "scenario::tests::editor_import_input_ui::input_ui::malformed_input::\
                           malformed_custom_input_subprocess_helper";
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
    assert_typed_rejection_preserves_frame_state();
}

fn assert_typed_rejection_preserves_frame_state() {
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
    let action = action_id(&input, "Debug/Hand").unwrap();
    let type_id = custom_value_type_id("HandJoint");
    let valid_schema_hash = input.action_maps.custom_value_schema_hash(type_id);
    let mut provider = MockProvider::new();
    provider.enqueue(RawInputEvent {
        device_id: DeviceId(7),
        control_path: "XRController/Left/Joint".to_owned(),
        value: ActionValue::custom(type_id, valid_schema_hash.wrapping_add(1), [1, 2, 3, 4]),
    });
    input.set_provider(Box::new(provider));

    let before = InputProjection::capture(&input, action);
    let error = input
        .poll_tick()
        .expect_err("malformed custom input must return a typed rejection");
    let after = InputProjection::capture(&input, action);

    assert_eq!(
        error,
        InputPollError::CustomValueSchemaHashMismatch {
            location: InputValueLocation::RawEvent {
                control_path: "XRController/Left/Joint".to_owned(),
            },
            value_type: "HandJoint".to_owned(),
            type_id,
            expected: valid_schema_hash,
            actual: valid_schema_hash.wrapping_add(1),
        },
        "the public boundary must return the typed schema-hash rejection"
    );
    assert!(!after.action_actuated(), "malformed input must not actuate");
    assert_eq!(
        after.pending_action_event_count(),
        0,
        "malformed input must not publish an action event"
    );
    assert_eq!(
        after.known_device_count(),
        before.known_device_count(),
        "malformed input must not alter the device projection"
    );
    assert_eq!(
        after, before,
        "the public boundary must reject the malformed payload with a typed error and leave \
         frame and snapshot state untouched"
    );
}
