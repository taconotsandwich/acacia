use super::*;
use acacia_scripting_core::abi::Out;

#[test]
fn device_event_copy_is_atomic_and_keeps_the_rust_unpaired_event() {
    use acacia_input::provider::{DeviceInfo, MockProvider, PlatformUserId};
    let mut provider = MockProvider::with_devices(vec![DeviceInfo {
        id: DeviceId(7),
        layout: "Gamepad".into(),
        name: "Test pad".into(),
        platform_user: PlatformUserId::new(42),
        controls: Vec::new(),
    }]);
    provider.enqueue(QueuedInputEvent {
        device_id: DeviceId(7),
        control_path: "Gamepad/South".into(),
        value: ActionValue::Bool(true),
    });
    let mut input = InputResource::new();
    input.set_provider(Box::new(provider));
    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(input);
    app.add_plugin(acacia_input::InputPlugin);
    app.update();
    let before = app
        .world
        .read_events::<acacia_input::InputUnpairedDeviceUse>()
        .unwrap()
        .to_vec();
    let mut required = 0;
    let mut records = [acacia_scripting_core::FfiInputDeviceEvent {
        device_id: 0,
        layout_id: 0,
        platform_user: 0,
        control_id: 0,
        kind: 0,
        name_offset: 0,
        name_len: 0,
    }; 2];
    let mut text = [0u8; 16];
    let (query, short, copied, repeated) = enter_world(&mut app.world, |_| {
        // SAFETY: Both buffers are null, the size query `acacia_input_drain_device_events`
        // documents, so only the local `required` slot is written.
        let query = unsafe {
            acacia_input_drain_device_events(
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                0,
                Out::from(&mut required),
            )
        };
        // SAFETY: `records` holds two aligned, writable events and only 1 is passed, and `text` is
        // a 16-byte array passed with 16, so the export writes only inside these locals, which this
        // closure borrows exclusively.
        let short = unsafe {
            acacia_input_drain_device_events(
                records.as_mut_ptr(),
                1,
                text.as_mut_ptr(),
                16,
                Out::from(&mut required),
            )
        };
        // SAFETY: `records` holds two events and `text` 16 bytes, exactly the capacities passed,
        // and the closure holds the only borrows of both.
        let copied = unsafe {
            acacia_input_drain_device_events(
                records.as_mut_ptr(),
                2,
                text.as_mut_ptr(),
                16,
                Out::from(&mut required),
            )
        };
        // SAFETY: Null buffers with capacity 0 make this a size query again, so the export writes
        // only `required`.
        let repeated = unsafe {
            acacia_input_drain_device_events(
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                0,
                Out::from(&mut required),
            )
        };
        (query, short, copied, repeated)
    })
    .expect("no world is bound");
    assert_eq!((query, short, copied, repeated), (2, 2, 2, 0));
    assert_eq!(records[0].kind, 0);
    assert_eq!(records[1].kind, 2);
    assert_eq!(records[0].platform_user, 42);
    assert_eq!(&text[..8], b"Test pad");
    assert_eq!(before.len(), 1);
    assert_eq!(
        app.world
            .read_events::<acacia_input::InputUnpairedDeviceUse>()
            .unwrap()
            .as_ref(),
        before.as_slice()
    );
    let connected = app
        .world
        .read_events::<acacia_input::plugin::DeviceConnectedEvent>()
        .unwrap();
    assert_eq!(connected.len(), 1);
    assert_eq!(connected[0].device_name, "Test pad");
    assert_eq!(connected[0].platform_user, PlatformUserId::new(42));
    drop(connected);

    app.world
        .resource_mut::<InputResource>()
        .set_provider(Box::new(MockProvider::with_devices(vec![])));
    app.update();
    // SAFETY: `records` (two events) and `text` (16 bytes) live in the test frame past this closure
    // and are passed with exactly their lengths, so the disconnect copy stays in bounds.
    let disconnected_copy = enter_world(&mut app.world, |_| unsafe {
        acacia_input_drain_device_events(
            records.as_mut_ptr(),
            2,
            text.as_mut_ptr(),
            16,
            Out::from(&mut required),
        )
    })
    .expect("no world is bound");
    assert_eq!(disconnected_copy, 1);
    assert_eq!(records[0].kind, 1);
    assert_eq!(records[0].platform_user, 42);
    let disconnected = app
        .world
        .read_events::<acacia_input::plugin::DeviceDisconnectedEvent>()
        .unwrap();
    assert_eq!(disconnected.len(), 1);
    assert_eq!(disconnected[0].device_name, "Test pad");
    assert_eq!(disconnected[0].platform_user, PlatformUserId::new(42));
}

#[test]
fn scheme_events_reach_both_consumers_once() {
    let mut input = InputResource::new();
    input.set_provider(Box::new(
        acacia_input::provider::MockProvider::with_keyboard_and_mouse(),
    ));
    input.action_maps.schemes = ["first", "second"]
        .into_iter()
        .map(|name| acacia_input::mapping::ControlScheme {
            name: name.into(),
            requires: vec!["Keyboard".into()],
            default: name == "first",
        })
        .collect();
    let primary = input.primary_user();
    input.set_scheme(primary, "first").unwrap();
    input.set_scheme(primary, "second").unwrap();
    let mut app = acacia_app::App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(input);
    app.add_plugin(acacia_input::InputPlugin);
    app.update();
    let mut records = [acacia_scripting_core::FfiSchemeChange {
        previous_offset: 0,
        previous_len: 0,
        current_offset: 0,
        current_len: 0,
    }; 2];
    let mut text = [0u8; 64];
    let mut required = 0;
    // SAFETY: `records` holds two `FfiSchemeChange` entries and `text` 64 bytes, exactly the
    // capacities passed, and both outlive this closure.
    let copied = enter_world(&mut app.world, |_| unsafe {
        acacia_input_drain_scheme_changes(
            0,
            records.as_mut_ptr(),
            2,
            text.as_mut_ptr(),
            64,
            Out::from(&mut required),
        )
    })
    .expect("no world is bound");
    assert_eq!(copied, 2);
    let events = app
        .world
        .read_events::<acacia_input::plugin::SchemeChangedEvent>()
        .unwrap();
    assert_eq!(
        events
            .iter()
            .map(|event| event.new_scheme.as_str())
            .collect::<Vec<_>>(),
        vec!["first", "second"]
    );
    assert!(events.iter().all(|event| event.user == primary));
    drop(events);
    app.update();
    assert!(
        app.world
            .read_events::<acacia_input::plugin::SchemeChangedEvent>()
            .unwrap()
            .is_empty()
    );
    app.world
        .resource_mut::<InputResource>()
        .set_scheme(primary, "first")
        .unwrap();
    app.update();
    assert_eq!(
        app.world
            .read_events::<acacia_input::plugin::SchemeChangedEvent>()
            .unwrap()
            .len(),
        1
    );
    // Rust publication must advance even when no managed consumer drains its batch.
    app.update();
    assert!(
        app.world
            .read_events::<acacia_input::plugin::SchemeChangedEvent>()
            .unwrap()
            .is_empty()
    );
}
