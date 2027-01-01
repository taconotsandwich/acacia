use super::*;

#[test]
fn device_events_reach_unified_queue_without_losing_rust_unpaired_event() {
    use acacia_input::provider::{InputDeviceDescription, MockProvider, PlatformUserId};
    let mut provider = MockProvider::with_devices(vec![InputDeviceDescription {
        id: InputDeviceId(7),
        layout: "Gamepad".into(),
        name: "Test pad".into(),
        platform_user: PlatformUserId::new(42),
        controls: Vec::new(),
    }]);
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(7),
        control_path: "Gamepad/South".into(),
        value: InputValue::Button(true),
    });
    let mut input = InputState::new();
    input.set_provider(Box::new(provider));
    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(input.into_input());
    app.add_plugin(acacia_input::InputPlugin);
    app.update();

    let (records, arena) = enter_world(&mut app.world, |_| drain_input_engine_events()).expect("no world is bound");
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].event_id, acacia_events::EventId::INPUT_DEVICE_CONNECTED.0);
    assert_eq!(records[0].subject_u64, 42);
    let mut r0 = acacia_events::ArenaReader::new(
        &arena[records[0].payload_offset as usize..(records[0].payload_offset + records[0].payload_len) as usize],
    );
    assert_eq!(r0.read_str(), Some("Test pad"));
    assert_eq!(records[1].event_id, acacia_events::EventId::INPUT_UNPAIRED_DEVICE_USE.0);

    let (repeated, _) = enter_world(&mut app.world, |_| drain_input_engine_events()).expect("no world is bound");
    assert!(repeated.is_empty());

    let unpaired = app.world.read_events::<acacia_input::InputUnpairedDeviceUse>().unwrap();
    assert_eq!(unpaired.len(), 1);
    let connected = app.world.read_events::<acacia_input::InputDeviceChange>().unwrap();
    assert_eq!(connected.len(), 1);
    assert_eq!(connected[0].kind, acacia_input::InputDeviceChangeKind::Connected);
    assert_eq!(connected[0].device.name(), "Test pad");
    drop((unpaired, connected));

    InputState::of_mut(&mut app.world.resource_mut::<Input>())
        .set_provider(Box::new(MockProvider::with_devices(vec![])));
    app.update();

    let (disconnected_records, _) =
        enter_world(&mut app.world, |_| drain_input_engine_events()).expect("no world is bound");
    assert_eq!(disconnected_records.len(), 1);
    assert_eq!(
        disconnected_records[0].event_id,
        acacia_events::EventId::INPUT_DEVICE_DISCONNECTED.0
    );
    assert_eq!(disconnected_records[0].subject_u64, 42);
    let disconnected = app.world.read_events::<acacia_input::InputDeviceChange>().unwrap();
    assert_eq!(disconnected.len(), 1);
    assert_eq!(disconnected[0].kind, acacia_input::InputDeviceChangeKind::Disconnected);
    assert_eq!(disconnected[0].device.name(), "Test pad");
}

#[test]
fn scheme_events_reach_both_consumers_once() {
    let mut input = InputState::new();
    input.set_provider(Box::new(acacia_input::provider::MockProvider::with_keyboard_and_mouse()));
    input.action_maps.schemes = ["first", "second"]
        .into_iter()
        .map(|name| acacia_input::engine::control_scheme_new(name, vec!["Keyboard".into()], name == "first"))
        .collect();
    let primary = input.primary_user();
    input.set_scheme(primary, "first").unwrap();
    input.set_scheme(primary, "second").unwrap();
    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(input.into_input());
    app.add_plugin(acacia_input::InputPlugin);
    app.update();

    let (records, _) = enter_world(&mut app.world, |_| drain_input_engine_events()).expect("no world is bound");
    let scheme_records: Vec<_> = records
        .iter()
        .filter(|r| r.event_id == acacia_events::EventId::INPUT_SCHEME_CHANGED.0)
        .collect();
    assert_eq!(scheme_records.len(), 2);

    let events = app
        .world
        .read_events::<acacia_input::plugin::ControlSchemeChanged>()
        .unwrap();
    assert_eq!(
        events
            .iter()
            .map(|event| event.current.name.as_str())
            .collect::<Vec<_>>(),
        vec!["first", "second"]
    );
    drop(events);
    app.update();
    assert!(
        app.world
            .read_events::<acacia_input::plugin::ControlSchemeChanged>()
            .unwrap()
            .is_empty()
    );
    InputState::of_mut(&mut app.world.resource_mut::<Input>())
        .set_scheme(primary, "first")
        .unwrap();
    app.update();
    assert_eq!(
        app.world
            .read_events::<acacia_input::plugin::ControlSchemeChanged>()
            .unwrap()
            .len(),
        1
    );
    app.update();
    assert!(
        app.world
            .read_events::<acacia_input::plugin::ControlSchemeChanged>()
            .unwrap()
            .is_empty()
    );
}
