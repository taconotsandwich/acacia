use super::*;

#[test]
fn binding_kinds_keep_their_abi_numbers() {
    let kinds = [
        InputControlBindingKind::None,
        InputControlBindingKind::Button,
        InputControlBindingKind::Axis,
        InputControlBindingKind::Vector2,
    ];
    assert_eq!(kinds.map(input_control_binding_kind_number), [0, 1, 2, 3]);
}

#[test]
fn value_kinds_keep_their_abi_numbers() {
    let names = [
        "InputValue",
        "Button",
        "Axis",
        "Vector2",
        "Vector3",
        "Quaternion",
        "Pose",
        "HandJoint",
    ];
    let numbers = names.map(|name| input_value_kind_number(&input_value_kind_from_editor_name(name)));
    assert_eq!(numbers, [0, 1, 2, 3, 4, 5, 6, 255]);
}

#[test]
fn a_pose_crosses_as_its_position_then_its_rotation() {
    let pose = InputValue::Pose {
        position: acacia_core::Vector3::new(1.0, 2.0, 3.0),
        rotation: acacia_core::Quaternion::new(4.0, 5.0, 6.0, 7.0),
    };
    assert_eq!(action_value_parts(&pose).values, [1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
}

#[test]
fn a_custom_value_crosses_with_its_actuation_amount() {
    let value = InputValue::custom_with_actuation(42, 99, true, 0.75, [1, 2]);
    let parts = action_value_parts(&value);
    assert_eq!(parts.value_type, 255);
    assert_eq!(parts.values[0], 0.75);
    assert_eq!(
        (parts.custom_type_id, parts.custom_schema_hash, parts.custom_actuated),
        (42, 99, 1)
    );
    assert_eq!(parts.payload, [1, 2]);
}
