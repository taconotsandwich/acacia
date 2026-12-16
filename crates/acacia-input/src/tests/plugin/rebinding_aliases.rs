#[test]
fn an_already_actuated_alias_stick_requires_release_before_rebinding() {
    let mut input = users_fixture();
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    users_poll(
        &mut input,
        &[(10, "Gamepad/axis/LeftStickX", InputValue::Axis(0.75))],
    );
    let movement = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    let slot = input
        .binding_slot(user, movement, "", 0, crate::InputCompositePart::None)
        .unwrap();
    let handle = input
        .start_rebind(&slot, crate::InputRebindOptions::default())
        .unwrap();
    users_poll(
        &mut input,
        &[(10, "Gamepad/axis/LeftStickY", InputValue::Axis(0.1))],
    );
    assert_eq!(
        input.rebind_status(handle),
        Some(&crate::rebind::InputRebindStatus::Listening)
    );
    users_poll(
        &mut input,
        &[
            (10, "Gamepad/axis/LeftStickX", InputValue::Axis(0.0)),
            (10, "Gamepad/axis/LeftStickY", InputValue::Axis(0.0)),
        ],
    );
    assert_eq!(
        input.rebind_status(handle),
        Some(&crate::rebind::InputRebindStatus::Listening)
    );
    users_poll(
        &mut input,
        &[(10, "Gamepad/axis/LeftStickY", InputValue::Axis(0.75))],
    );
    assert_eq!(
        input.rebind_status(handle),
        Some(&crate::rebind::InputRebindStatus::Completed {
            path: "Gamepad/LeftStick".into(),
        })
    );
}
