use acacia_input::{
    DeviceId, InputContextDescriptor, InputPollError, InputResource, InputValueLocation,
    config::InputConfig,
    provider::{MockProvider, QueuedInputEvent},
    types::{ActionValue, custom_value_type_id},
};

use super::super::super::contained::{require_contained_helper_passes, require_helper_marker};
use crate::scenario::reviewed_input::{CUSTOM_CONFIG, InputProjection, action_id};

const HELPER_ENV: &str = "ACACIA_ACCEPTANCE_MALFORMED_INPUT_HELPER";
const HELPER_TEST: &str = "scenario::tests::editor_import_input_ui::input_ui::malformed_input::\
                           malformed_custom_input_subprocess_helper";
#[test]
fn malformed_custom_input_is_reported_and_skipped() {
    require_contained_helper_passes(
        HELPER_TEST,
        HELPER_ENV,
        "malformed custom input reported and skipped",
    );
}

#[test]
#[ignore = "subprocess helper"]
fn malformed_custom_input_subprocess_helper() {
    require_helper_marker(HELPER_ENV);
    assert_malformed_event_is_reported_and_skipped();
}

fn assert_malformed_event_is_reported_and_skipped() {
    let config =
        InputConfig::from_asset_toml(CUSTOM_CONFIG).expect("reviewed custom map must parse");
    let mut input = InputResource::new();
    let prepared = input
        .prepare_asset_maps("reviewed", &config)
        .expect("reviewed asset must build publicly");
    input.apply_prepared_asset_maps(prepared);
    input
        .primary_mut()
        .context_stack
        .push(InputContextDescriptor {
            name: "Debug".to_owned(),
            priority: 0,
            map: "Debug".to_owned(),
            blocking: acacia_input::InputBlocking::None,
        })
        .expect("input context should fit");
    let action = action_id(&input, "Debug/Hand").unwrap();
    let type_id = custom_value_type_id("HandJoint");
    let valid_schema_hash = input.action_maps.custom_value_schema_hash(type_id);
    let mut provider = MockProvider::new();
    provider.enqueue(QueuedInputEvent {
        device_id: DeviceId(7),
        control_path: "XRController/Left/Joint".into(),
        value: ActionValue::custom(type_id, valid_schema_hash.wrapping_add(1), [1, 2, 3, 4]),
    });
    input.set_provider(Box::new(provider));

    let before = InputProjection::capture(&input, action);
    input
        .poll_tick(1.0 / 60.0)
        .expect("a malformed raw event is skipped, not a failed poll");
    let after = InputProjection::capture(&input, action);

    assert_eq!(
        input.rejected_events,
        vec![InputPollError::CustomValueSchemaHashMismatch {
            location: InputValueLocation::RawEvent {
                control_path: "XRController/Left/Joint".to_owned(),
            },
            value_type: "HandJoint".to_owned(),
            type_id,
            expected: valid_schema_hash,
            actual: valid_schema_hash.wrapping_add(1),
        }],
        "the poll must report the typed schema-hash rejection"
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
    assert_eq!(after.frame(), before.frame() + 1, "the poll still advances");
    assert_eq!(
        after.without_clock(),
        before.without_clock(),
        "the malformed payload must reach no device, raw control, action or event"
    );
}
