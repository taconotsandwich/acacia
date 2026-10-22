use crate::provider::DeviceInfo;

include!("raw.rs");
include!("devices.rs");
include!("schemes.rs");
include!("retained_changes.rs");
include!("actions.rs");
include!("button_edges.rs");
include!("poll.rs");
include!("accessibility.rs");
include!("phases.rs");
include!("winning_binding.rs");
include!("history.rs");

pub(super) fn detect_and_update_scheme(events: &[RawInputEvent], input: &mut InputResource) {
    let (detected_scheme, scheme_used) = detect_scheme(
        events,
        &input.action_maps,
        input.providers.devices(),
        input.scheme_used,
    );
    input.scheme_used = scheme_used;
    apply_detected_scheme(detected_scheme, input);
}

#[test]
fn input_poll_drains_pending_providers_without_replacing_existing_ones() {
    let mut app = App::new();
    app.add_resource(acacia_app::Time::new());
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

include!("inactive_map.rs");

include!("blocking.rs");

include!("defaults.rs");

include!("reload.rs");

include!("project_schemes.rs");

include!("sticks.rs");

include!("directions.rs");

include!("delta_processor.rs");

include!("actuated.rs");

include!("assets_only.rs");
