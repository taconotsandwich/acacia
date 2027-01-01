#[derive(Default)]
struct U9ActionReads {
    first: Vec<Vec<crate::ActionEvent>>,
    second: Vec<Vec<crate::ActionEvent>>,
}

impl Resource for U9ActionReads {}

fn u9_first_reader(
    mut reads: acacia_ecs::system::param::ResMut<U9ActionReads>,
    events: acacia_ecs::system::param::EventReader<crate::ActionEvent>,
) {
    reads.first.push(events.read().to_vec());
}

fn u9_second_reader(
    mut reads: acacia_ecs::system::param::ResMut<U9ActionReads>,
    events: acacia_ecs::system::param::EventReader<crate::ActionEvent>,
) {
    reads.second.push(events.read().to_vec());
}

fn u9_provider(events: &[(u32, &str, InputValue)]) -> MockProvider {
    let mut provider = MockProvider::with_devices(user_test_devices());
    for (device, path, value) in events {
        provider.enqueue(QueuedInputEvent {
            device_id: InputDeviceId(*device),
            control_path: (*path).to_owned().into(),
            value: value.clone(),
        });
    }
    provider
}

fn u9_event_app(mut input: InputState, events: &[(u32, &str, InputValue)]) -> App {
    input.set_provider(Box::new(u9_provider(events)));
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(input.into_input());
    app.add_plugin(InputPlugin);
    app.add_resource(U9ActionReads::default());
    app.add_system(Phase::Update, u9_first_reader);
    app.add_system(Phase::Update, u9_second_reader);
    app
}

fn u9_event_kinds(events: &[crate::ActionEvent]) -> Vec<crate::InputActionEvent> {
    events.iter().map(|event| event.event).collect()
}

#[test]
fn system_reads_performed_once_and_actuated_every_held_frame() {
    use crate::InputActionEvent::{Actuated, Performed, Started};

    let mut input = users_fixture();
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    let mut app = u9_event_app(input, &[(10, "Gamepad/South", InputValue::Button(true))]);
    for _ in 0..3 {
        app.update();
    }

    let reads = app.world.resource::<U9ActionReads>();
    assert_eq!(
        reads
            .first
            .iter()
            .map(|events| u9_event_kinds(events))
            .collect::<Vec<_>>(),
        vec![
            vec![Started, Performed, Actuated],
            vec![Actuated],
            vec![Actuated]
        ],
    );
    for event in reads.first.iter().flatten() {
        assert_eq!(event.user, user);
        assert_eq!(event.action, fire);
        assert_eq!(event.value, InputValue::Button(true));
        assert_eq!(event.device, Some(InputDeviceId(10)));
    }
}

#[test]
fn two_systems_both_read_every_action_event() {
    let mut input = users_fixture();
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    let mut app = u9_event_app(input, &[(10, "Gamepad/South", InputValue::Button(true))]);
    for _ in 0..3 {
        app.update();
    }

    let reads = app.world.resource::<U9ActionReads>();
    assert_eq!(
        reads.first.iter().map(Vec::len).collect::<Vec<_>>(),
        vec![3, 1, 1]
    );
    assert_eq!(reads.second, reads.first);
    assert!(reads
        .second
        .iter()
        .flatten()
        .all(|event| { event.user == user && event.device == Some(InputDeviceId(10)) }));
}

fn u9_queue_events(app: &mut App, events: &[(u32, &str, InputValue)]) {
    InputState::of_mut(&mut app.world.resource_mut::<Input>())
        .set_provider(Box::new(u9_provider(events)));
}

#[test]
fn every_users_phase_events_precede_all_users_actuated_events() {
    use crate::InputActionEvent::{Actuated, Performed, Started};

    let mut input = users_fixture();
    let first = input.add_user().unwrap();
    let second = input.add_user().unwrap();
    input.pair(first, InputDeviceId(10)).unwrap();
    input.pair(second, InputDeviceId(20)).unwrap();
    let mut app = u9_event_app(
        input,
        &[
            (10, "Gamepad/South", InputValue::Button(true)),
            (20, "Gamepad/South", InputValue::Button(true)),
        ],
    );
    app.update();

    let reads = app.world.resource::<U9ActionReads>();
    let events = &reads.first[0];
    assert_eq!(
        events
            .iter()
            .map(|event| (event.user, event.event))
            .collect::<Vec<_>>(),
        vec![
            (first, Started),
            (first, Performed),
            (second, Started),
            (second, Performed),
            (first, Actuated),
            (second, Actuated),
        ],
    );
    for event in events {
        let expected_device = if event.user == first {
            InputDeviceId(10)
        } else {
            InputDeviceId(20)
        };
        assert_eq!(event.device, Some(expected_device));
    }
    assert_eq!(reads.second, reads.first);
}

#[test]
fn a_subframe_tap_publishes_all_phases_without_actuated_and_keeps_its_source() {
    use crate::InputActionEvent::{Canceled, Performed, Started};

    let mut input = users_fixture();
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    let mut app = u9_event_app(
        input,
        &[
            (10, "Gamepad/South", InputValue::Button(true)),
            (10, "Gamepad/South", InputValue::Button(false)),
        ],
    );
    app.update();
    app.update();

    let reads = app.world.resource::<U9ActionReads>();
    assert_eq!(
        u9_event_kinds(&reads.first[0]),
        vec![Started, Performed, Canceled]
    );
    assert!(reads.first[1].is_empty());
    assert_eq!(
        reads.first[0]
            .iter()
            .map(|event| event.value.clone())
            .collect::<Vec<_>>(),
        vec![
            InputValue::Button(true),
            InputValue::Button(true),
            InputValue::Button(false)
        ],
    );
    assert!(reads.first[0].iter().all(|event| {
        event.user == user && event.action == fire && event.device == Some(InputDeviceId(10))
    }));
}

#[test]
fn rejected_injected_input_does_not_republish_previous_action_events() {
    let mut input = users_fixture();
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    let fire = input.action_maps.maps["Gameplay"].actions["Fire"].action_id;
    let mut app = u9_event_app(input, &[(10, "Gamepad/South", InputValue::Button(true))]);
    app.update();
    InputState::of_mut(&mut app.world.resource_mut::<Input>())
        .user_mut(user)
        .unwrap()
        .inject_frame_input(FrameInput {
            frame: 2,
            timestamp: 0.25,
            delta_actions: Vec::new(),
            actions: vec![crate::FrameActionState {
                action_id: fire,
                phase: ActionPhase::Performed,
                value: InputValue::custom(
                    crate::custom_value_type_id("UnknownEventReplayPayload"),
                    1,
                    [1],
                ),
            }],
            actuated: Vec::new(),
        });
    app.update();
    app.update();

    let reads = app.world.resource::<U9ActionReads>();
    assert_eq!(
        reads.first.iter().map(Vec::len).collect::<Vec<_>>(),
        vec![3, 0, 0]
    );
    assert_eq!(reads.second, reads.first);
    assert_eq!(app.world.resource::<Input>().frame_number(), 1);
}

#[test]
fn passthrough_changes_keep_each_pads_source_when_the_live_winner_differs() {
    use crate::InputActionEvent::{Actuated, Performed};

    let asset = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Trigger]
type = "PassThrough"
[[maps.Gameplay.actions.Trigger.bindings]]
path = "Gamepad/LeftTrigger"
"#,
    )
    .unwrap();
    let mut input = crate::tests::resource_from_asset(&asset).unwrap();
    input.set_provider(Box::new(MockProvider::with_devices(user_test_devices())));
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    input.pair(user, InputDeviceId(11)).unwrap();
    let action = input.action_maps.maps["Gameplay"].actions["Trigger"].action_id;
    let mut app = u9_event_app(
        input,
        &[
            (10, "Gamepad/LeftTrigger", InputValue::Axis(0.25)),
            (11, "Gamepad/LeftTrigger", InputValue::Axis(0.75)),
        ],
    );
    app.update();
    u9_queue_events(
        &mut app,
        &[(10, "Gamepad/LeftTrigger", InputValue::Axis(0.5))],
    );
    app.update();
    u9_queue_events(
        &mut app,
        &[(11, "Gamepad/LeftTrigger", InputValue::Axis(0.125))],
    );
    app.update();

    let reads = app.world.resource::<U9ActionReads>();
    let performed: Vec<Vec<_>> = reads
        .first
        .iter()
        .map(|frame| {
            frame
                .iter()
                .filter(|event| event.event == Performed)
                .map(|event| (event.device, event.value.clone()))
                .collect()
        })
        .collect();
    assert_eq!(
        performed,
        vec![
            vec![
                (Some(InputDeviceId(10)), InputValue::Axis(0.25)),
                (Some(InputDeviceId(11)), InputValue::Axis(0.75))
            ],
            vec![(Some(InputDeviceId(10)), InputValue::Axis(0.5))],
            vec![(Some(InputDeviceId(11)), InputValue::Axis(0.125))],
        ]
    );
    let actuated: Vec<_> = reads
        .first
        .iter()
        .map(|frame| {
            frame
                .iter()
                .filter(|event| event.event == Actuated)
                .map(|event| (event.device, event.value.clone()))
                .collect::<Vec<_>>()
        })
        .collect();
    assert_eq!(
        actuated,
        vec![
            vec![(Some(InputDeviceId(11)), InputValue::Axis(0.75))],
            vec![(Some(InputDeviceId(11)), InputValue::Axis(0.75))],
            vec![(Some(InputDeviceId(10)), InputValue::Axis(0.5))],
        ]
    );
    assert!(reads
        .first
        .iter()
        .flatten()
        .all(|event| event.user == user && event.action == action));
    assert_eq!(reads.second, reads.first);
}

#[test]
fn phase_order_follows_raw_events_across_users_before_actuated() {
    use crate::InputActionEvent::{Actuated, Performed, Started};
    let mut input = users_fixture();
    let first = input.add_user().unwrap();
    let second = input.add_user().unwrap();
    input.pair(first, InputDeviceId(10)).unwrap();
    input.pair(second, InputDeviceId(20)).unwrap();
    let mut app = u9_event_app(
        input,
        &[
            (20, "Gamepad/South", InputValue::Button(true)),
            (10, "Gamepad/South", InputValue::Button(true)),
        ],
    );
    app.update();
    let reads = app.world.resource::<U9ActionReads>();
    assert_eq!(
        reads.first[0]
            .iter()
            .map(|event| (event.user, event.event))
            .collect::<Vec<_>>(),
        vec![
            (second, Started),
            (second, Performed),
            (first, Started),
            (first, Performed),
            (first, Actuated),
            (second, Actuated),
        ]
    );
}

#[test]
fn cancellation_keeps_the_released_winning_pad_instead_of_an_idle_first_pad() {
    let mut input = users_fixture();
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    input.pair(user, InputDeviceId(11)).unwrap();
    let mut app = u9_event_app(input, &[(11, "Gamepad/South", InputValue::Button(true))]);
    app.update();
    u9_queue_events(&mut app, &[(11, "Gamepad/South", InputValue::Button(false))]);
    app.update();
    let reads = app.world.resource::<U9ActionReads>();
    assert_eq!(reads.first[1].len(), 1);
    assert_eq!(reads.first[1][0].event, crate::InputActionEvent::Canceled);
    assert_eq!(reads.first[1][0].device, Some(InputDeviceId(11)));
}

#[test]
fn unrelated_keyboard_events_do_not_steal_a_composites_source_device() {
    let mut input = u4_resource(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Point]
type="Vector2"
[[maps.Gameplay.actions.Point.bindings]]
composite="OneModifier"
parts={modifier="Keyboard/Shift",binding="Mouse/axis/Position"}
"#,
    );
    let mut provider = MockProvider::with_keyboard_and_mouse();
    for (device, path, value) in [
        (0, "Keyboard/Shift", InputValue::Button(true)),
        (1, "Mouse/Position", InputValue::Vector2(Vector2::new(3.0, 4.0))),
    ] {
        provider.enqueue(QueuedInputEvent {
            device_id: InputDeviceId(device),
            control_path: path.into(),
            value,
        });
    }
    input.set_provider(Box::new(provider));
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(input.into_input());
    app.add_plugin(InputPlugin);
    app.add_resource(U9ActionReads::default());
    app.add_system(Phase::Update, u9_first_reader);
    app.update();
    let mut provider = MockProvider::with_keyboard_and_mouse();
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(0),
        control_path: "Keyboard/KeyQ".into(),
        value: InputValue::Button(true),
    });
    InputState::of_mut(&mut app.world.resource_mut::<Input>())
        .set_provider(Box::new(provider));
    app.update();
    let reads = app.world.resource::<U9ActionReads>();
    assert_eq!(reads.first[1].len(), 1);
    assert_eq!(reads.first[1][0].event, crate::InputActionEvent::Actuated);
    assert_eq!(reads.first[1][0].device, Some(InputDeviceId(1)));
}

#[test]
fn a_replacement_source_does_not_overwrite_the_canceled_interactions_device() {
    let mut input = u4_resource(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Fire]
type="Button"
[[maps.Gameplay.actions.Fire.bindings]]
path="Gamepad/South"
interaction="Hold(0.4)"
"#,
    );
    input.set_provider(Box::new(MockProvider::with_devices(user_test_devices())));
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(10)).unwrap();
    input.pair(user, InputDeviceId(11)).unwrap();
    let mut app = u9_event_app(
        input,
        &[
            (10, "Gamepad/South", InputValue::Button(true)),
            (11, "Gamepad/South", InputValue::Button(true)),
        ],
    );
    app.update();
    let devices = user_test_devices()
        .into_iter()
        .filter(|device| device.id != InputDeviceId(10))
        .collect();
    InputState::of_mut(&mut app.world.resource_mut::<Input>())
        .set_provider(Box::new(MockProvider::with_devices(devices)));
    app.update();
    let reads = app.world.resource::<U9ActionReads>();
    let canceled = reads.first[1]
        .iter()
        .find(|event| event.event == crate::InputActionEvent::Canceled)
        .unwrap();
    assert_eq!(canceled.device, Some(InputDeviceId(10)));
    let started = reads.first[1]
        .iter()
        .find(|event| event.event == crate::InputActionEvent::Started)
        .unwrap();
    assert_eq!(started.device, Some(InputDeviceId(11)));
    assert!(reads.first[1]
        .last()
        .is_some_and(|event| event.event == crate::InputActionEvent::Actuated
            && event.device == Some(InputDeviceId(11))));
}
