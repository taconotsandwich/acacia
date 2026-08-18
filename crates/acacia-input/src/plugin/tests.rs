use crate::provider::DeviceInfo;

include!("tests/raw.rs");
include!("tests/schemes.rs");
include!("tests/actions.rs");

#[test]
fn input_poll_drains_pending_providers_without_replacing_existing_ones() {
    let mut app = App::new();
    let mut input = InputResource::new();
    input.add_provider(Box::new(MockProvider::with_devices(vec![DeviceInfo {
        id: DeviceId(50),
        device_type: "Gamepad",
        name: "Pad".to_string(),
        controls: Vec::new(),
    }])));
    app.add_resource(input);
    app.add_resource(PendingInputProviders(vec![Box::new(
        MockProvider::with_keyboard_and_mouse(),
    )]));
    app.add_system(Phase::EarlyUpdate, input_poll);

    app.update();

    let input = app.world.resource::<InputResource>();
    let device_types = input
        .providers
        .devices()
        .iter()
        .map(|device| device.device_type)
        .collect::<Vec<_>>();
    assert!(device_types.contains(&"Gamepad"));
    assert!(device_types.contains(&"Keyboard"));
    assert!(device_types.contains(&"Mouse"));
    assert!(app.world.resource::<PendingInputProviders>().0.is_empty());
}
