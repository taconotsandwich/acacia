use super::*;
use crate::control_path::DeviceId;
use crate::plugin::process_raw_event;

fn event(
    interner: &mut ControlPathInterner,
    device: u32,
    path: &str,
    value: ActionValue,
) -> RawInputEvent {
    RawInputEvent {
        device_id: DeviceId(device),
        control: ControlId(interner.intern(path)),
        value,
    }
}

fn seed(
    previous: &mut RawDeviceState,
    interner: &mut ControlPathInterner,
    device: u32,
    path: &str,
    value: f32,
) {
    process_raw_event(
        &event(interner, device, path, ActionValue::Axis(value)),
        previous,
        interner,
    );
}

#[test]
fn two_subthreshold_components_make_one_actuated_stick_candidate() {
    let mut previous = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    seed(&mut previous, &mut interner, 10, "Gamepad/LeftStickX", 0.4);
    let incoming = event(
        &mut interner,
        10,
        "Gamepad/LeftStickY",
        ActionValue::Axis(0.4),
    );

    let candidate = stick_candidate(&incoming, &previous, &mut interner).unwrap();
    assert_eq!(candidate.device_id, DeviceId(10));
    assert_eq!(
        interner.resolve(candidate.control.0),
        Some("Gamepad/LeftStick")
    );
    assert_eq!(candidate.value, ActionValue::Vector2([0.4, 0.4]));
    assert!(candidate.value.as_f32() > 0.5);
}

#[test]
fn a_stick_candidate_never_uses_another_pads_component() {
    let mut previous = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    seed(&mut previous, &mut interner, 10, "Gamepad/LeftStickX", 0.9);
    seed(&mut previous, &mut interner, 20, "Gamepad/LeftStickX", 0.1);

    let candidate = stick_candidate(
        &event(
            &mut interner,
            20,
            "Gamepad/LeftStickY",
            ActionValue::Axis(0.4),
        ),
        &previous,
        &mut interner,
    )
    .unwrap();
    assert_eq!(candidate.device_id, DeviceId(20));
    assert_eq!(candidate.value, ActionValue::Vector2([0.1, 0.4]));
    assert!(candidate.value.as_f32() < 0.5);
}

#[test]
fn right_stick_capture_preserves_only_right_stick_state() {
    let mut previous = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    seed(&mut previous, &mut interner, 10, "Gamepad/LeftStickX", 0.9);
    seed(&mut previous, &mut interner, 10, "Gamepad/RightStickX", 0.2);

    let candidate = stick_candidate(
        &event(
            &mut interner,
            10,
            "Gamepad/axis/RightStickY",
            ActionValue::Axis(0.6),
        ),
        &previous,
        &mut interner,
    )
    .unwrap();
    assert_eq!(
        interner.resolve(candidate.control.0),
        Some("Gamepad/RightStick")
    );
    assert_eq!(candidate.value, ActionValue::Vector2([0.2, 0.6]));
}

#[test]
fn previous_axis_alias_can_supply_the_other_component() {
    let mut previous = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    seed(
        &mut previous,
        &mut interner,
        10,
        "Gamepad/axis/LeftStickX",
        0.4,
    );
    let candidate = stick_candidate(
        &event(
            &mut interner,
            10,
            "Gamepad/LeftStickY",
            ActionValue::Axis(0.4),
        ),
        &previous,
        &mut interner,
    )
    .unwrap();
    assert_eq!(candidate.value, ActionValue::Vector2([0.4, 0.4]));
}

#[test]
fn stick_masks_cover_aliases_and_preserve_an_unconsumed_component() {
    let left = [
        "Gamepad/LeftStick",
        "Gamepad/LeftStickX",
        "Gamepad/LeftStickY",
        "Gamepad/axis/LeftStick",
        "Gamepad/axis/LeftStickX",
        "Gamepad/axis/LeftStickY",
    ];
    let right = [
        "Gamepad/RightStick",
        "Gamepad/RightStickX",
        "Gamepad/RightStickY",
        "Gamepad/axis/RightStick",
        "Gamepad/axis/RightStickX",
        "Gamepad/axis/RightStickY",
    ];
    for paths in [left, right] {
        for index in [0, 3] {
            assert_eq!(mask_paths(paths[index]), paths);
        }
        for axis in [0, 1] {
            for index in [axis + 1, axis + 4] {
                assert_eq!(
                    mask_paths(paths[index]),
                    vec![paths[axis + 1], paths[axis + 4]]
                );
            }
        }
    }
    assert_eq!(
        mask_paths("Gamepad/South"),
        vec!["Gamepad/South", "Gamepad/axis/South"]
    );
    assert_eq!(mask_paths("Keyboard/Space"), vec!["Keyboard/Space"]);
}

#[test]
fn consumed_group_observes_aggregate_release_then_reactuation() {
    let mut previous = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    seed(&mut previous, &mut interner, 10, "Gamepad/LeftStickX", 0.4);
    seed(&mut previous, &mut interner, 10, "Gamepad/LeftStickY", 0.4);
    let release = event(
        &mut interner,
        10,
        "Gamepad/axis/LeftStickY",
        ActionValue::Axis(0.0),
    );
    let released = candidate_for_path("Gamepad/LeftStick", &release, &previous, &interner).unwrap();
    assert_eq!(released, ActionValue::Vector2([0.4, 0.0]));
    assert!(released.as_f32() <= 0.5);

    seed(&mut previous, &mut interner, 10, "Gamepad/LeftStickY", 0.0);
    let press = event(
        &mut interner,
        10,
        "Gamepad/LeftStickY",
        ActionValue::Axis(0.4),
    );
    let rearmed = candidate_for_path("Gamepad/LeftStick", &press, &previous, &interner).unwrap();
    assert_eq!(rearmed, ActionValue::Vector2([0.4, 0.4]));
    assert!(rearmed.as_f32() > 0.5);
}

#[test]
fn candidate_lookup_matches_exact_and_alias_paths_without_crossing_controls() {
    let previous = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    let axis = event(
        &mut interner,
        10,
        "Gamepad/axis/LeftTrigger",
        ActionValue::Axis(0.7),
    );
    assert_eq!(
        candidate_for_path("Gamepad/LeftTrigger", &axis, &previous, &interner),
        Some(ActionValue::Axis(0.7))
    );
    let release = event(
        &mut interner,
        10,
        "Keyboard/Space",
        ActionValue::Bool(false),
    );
    assert_eq!(
        candidate_for_path("Keyboard/Space", &release, &previous, &interner),
        Some(ActionValue::Bool(false))
    );
    for path in ["Keyboard/Enter", "Gamepad/LeftStick", "Mouse/Left"] {
        assert_eq!(
            candidate_for_path(path, &release, &previous, &interner),
            None
        );
    }
    let right = event(
        &mut interner,
        10,
        "Gamepad/RightStickY",
        ActionValue::Axis(0.8),
    );
    assert_eq!(
        candidate_for_path("Gamepad/LeftStick", &right, &previous, &interner),
        None
    );
    let left_y = event(
        &mut interner,
        10,
        "Gamepad/LeftStickY",
        ActionValue::Axis(0.8),
    );
    assert_eq!(
        candidate_for_path("Gamepad/LeftStickX", &left_y, &previous, &interner),
        None
    );
    assert!(stick_candidate(&release, &previous, &mut interner).is_none());
}

#[test]
fn aggregate_input_can_update_a_masked_component() {
    let previous = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    let aggregate = event(
        &mut interner,
        10,
        "Gamepad/LeftStick",
        ActionValue::Vector2([0.2, 0.7]),
    );
    assert_eq!(
        candidate_for_path("Gamepad/axis/LeftStickY", &aggregate, &previous, &interner),
        Some(ActionValue::Axis(0.7))
    );
    assert_eq!(
        candidate_for_path("Gamepad/RightStickY", &aggregate, &previous, &interner),
        None
    );
}
