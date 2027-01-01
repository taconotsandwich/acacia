#[test]
fn press_on_an_unpaired_pad_is_reported_once_and_stick_motion_is_not() {
    let mut input = users_fixture();
    users_poll(
        &mut input,
        &[
            (10, "Gamepad/South", InputValue::Button(true)),
            (10, "Gamepad/South", InputValue::Button(true)),
            (11, "Gamepad/LeftStickX", InputValue::Axis(0.75)),
        ],
    );
    let device = crate::device::InputDevice::of(input.layouts(), input.device_description(InputDeviceId(10)).unwrap());
    assert_eq!(
        input.pending_unpaired_device_uses,
        vec![crate::InputUnpairedDeviceUse {
            device,
            control: crate::device_control::InputControlPath::of_gamepad_button(crate::gamepad::GamepadButton::South),
        }]
    );
    users_poll(&mut input, &[]);
    assert!(input.pending_unpaired_device_uses.is_empty());
}

#[test]
fn only_unowned_device_presses_are_reported_even_when_primary_reads_them() {
    let mut input = users_fixture();
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    users_poll(
        &mut input,
        &[
            (10, "Gamepad/South", InputValue::Button(true)),
            (20, "Gamepad/South", InputValue::Button(true)),
        ],
    );
    assert_eq!(
        input
            .pending_unpaired_device_uses
            .iter()
            .map(|event| event.device.id())
            .collect::<Vec<_>>(),
        vec![InputDeviceId(20)]
    );
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    assert!(input.primary().intent_log.is_pressed(fire));
    assert!(input.user(user).unwrap().intent_log.is_pressed(fire));
}

#[test]
fn an_unpaired_device_must_release_before_joining_again_after_its_user_is_removed() {
    let mut input = users_fixture();
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    users_poll(
        &mut input,
        &[(10, "Gamepad/South", InputValue::Button(true))],
    );
    assert!(input.pending_unpaired_device_uses.is_empty());
    input.remove_user(user).unwrap();
    users_poll(
        &mut input,
        &[(10, "Gamepad/South", InputValue::Button(true))],
    );
    assert!(input.pending_unpaired_device_uses.is_empty());
    users_poll(
        &mut input,
        &[
            (10, "Gamepad/South", InputValue::Button(false)),
            (10, "Gamepad/South", InputValue::Button(true)),
        ],
    );
    assert_eq!(input.pending_unpaired_device_uses.len(), 1);
    assert_eq!(input.pending_unpaired_device_uses[0].device.id(), InputDeviceId(10));
}

#[derive(Default)]
struct UnpairedUseReads {
    first: Vec<Vec<crate::InputUnpairedDeviceUse>>,
    second: Vec<Vec<crate::InputUnpairedDeviceUse>>,
}
impl Resource for UnpairedUseReads {}

fn first_unpaired_use_reader(
    mut reads: acacia_ecs::system::param::ResMut<UnpairedUseReads>,
    events: acacia_ecs::system::param::EventReader<crate::InputUnpairedDeviceUse>,
) {
    reads.first.push(events.read().to_vec());
}

fn second_unpaired_use_reader(
    mut reads: acacia_ecs::system::param::ResMut<UnpairedUseReads>,
    events: acacia_ecs::system::param::EventReader<crate::InputUnpairedDeviceUse>,
) {
    reads.second.push(events.read().to_vec());
}

#[test]
fn unpaired_press_reaches_both_systems_in_its_frame_without_replay() {
    let mut input = users_fixture();
    let mut provider = MockProvider::with_devices(user_test_devices());
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(10),
        control_path: "Gamepad/South".into(),
        value: InputValue::Button(true),
    });
    input.set_provider(Box::new(provider));
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(input.into_input());
    app.add_plugin(InputPlugin);
    app.add_resource(UnpairedUseReads::default());
    app.add_system(Phase::Update, first_unpaired_use_reader);
    app.add_system(Phase::Update, second_unpaired_use_reader);
    app.update();
    app.update();
    let reads = app.world.resource::<UnpairedUseReads>();
    assert_eq!(
        reads.first.iter().map(Vec::len).collect::<Vec<_>>(),
        vec![1, 0]
    );
    assert_eq!(reads.second, reads.first);
    assert_eq!(reads.first[0][0].device.id(), InputDeviceId(10));
}

#[test]
fn rejected_injected_input_does_not_republish_the_previous_unpaired_press() {
    let mut input = users_fixture();
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    let mut provider = MockProvider::with_devices(user_test_devices());
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(10),
        control_path: "Gamepad/South".into(),
        value: InputValue::Button(true),
    });
    input.set_provider(Box::new(provider));
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(input.into_input());
    app.add_plugin(InputPlugin);
    app.add_resource(UnpairedUseReads::default());
    app.add_system(Phase::Update, first_unpaired_use_reader);
    app.update();
    InputState::of_mut(&mut app.world.resource_mut::<Input>())
        .primary_mut()
        .inject_frame_input(FrameInput {
            delta_actions: Vec::new(),
            frame: 2,
            timestamp: 0.25,
            actions: vec![crate::FrameActionState {
                action_id: fire,
                phase: ActionPhase::Performed,
                value: InputValue::custom(
                    crate::custom_value_type_id("UnregisteredReplayPayload"),
                    1,
                    [1],
                ),
            }],
            actuated: vec![],
        });
    app.update();
    app.update();
    let reads = app.world.resource::<UnpairedUseReads>();
    assert_eq!(
        reads.first.iter().map(Vec::len).collect::<Vec<_>>(),
        vec![1, 0, 0]
    );
    assert_eq!(app.world.resource::<Input>().frame_number(), 1);
}
