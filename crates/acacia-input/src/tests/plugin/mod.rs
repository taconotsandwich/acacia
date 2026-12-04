use crate::provider::{DeviceInfo, QueuedInputEvent};

include!("devices.rs");
include!("raw.rs");
include!("raw_values.rs");
include!("schemes.rs");
include!("retained_changes.rs");
include!("actions.rs");
include!("button_edges.rs");
include!("poll.rs");
include!("accessibility.rs");
include!("phases.rs");
include!("winning_binding.rs");
include!("history.rs");
include!("usages.rs");

pub(super) fn detect_and_update_scheme(events: &[QueuedInputEvent], input: &mut InputResource) {
    let events: Vec<RawInputEvent> = events
        .iter()
        .map(|event| event.clone().intern(&mut input.interner))
        .collect();
    let devices: Vec<_> = input
        .providers
        .devices()
        .iter()
        .map(|device| (device.id, device.layout.clone()))
        .collect();
    let state = input.primary();
    let (detected_scheme, scheme_used) = detect_scheme(
        &events,
        &input.interner,
        &input.action_maps,
        &input.layouts,
        state.active_scheme.as_deref(),
        &devices,
        state.scheme_used,
    );
    let handle = input.primary_user();
    let frame = input.frame;
    let state = input.primary_mut();
    state.scheme_used = scheme_used;
    apply_detected_scheme(detected_scheme, handle, state, frame);
}

#[test]
fn input_poll_drains_pending_providers_without_replacing_existing_ones() {
    let mut app = App::new();
    app.add_resource(acacia_app::Time::new());
    let mut input = InputResource::new();
    input.add_provider(Box::new(MockProvider::with_devices(vec![DeviceInfo {
        id: DeviceId(50),
        layout: "Gamepad".into(),
        name: "Pad".to_string(),
        platform_user: None,
        controls: Vec::new(),
    }])));
    app.add_resource(input);
    app.add_resource(PendingInputProviders(vec![Box::new(
        MockProvider::with_keyboard_and_mouse(),
    )]));
    app.add_event::<DeviceConnectedEvent>();
    app.add_event::<DeviceDisconnectedEvent>();
    app.add_event::<SchemeChangedEvent>();
    app.add_event::<InputUnpairedDeviceUse>();
    app.add_event::<crate::InputRebindFinished>();
    app.add_event::<crate::ActionEvent>();
    app.add_system(Phase::EarlyUpdate, input_poll);

    app.update();

    let input = app.world.resource::<InputResource>();
    let device_types = input
        .providers
        .devices()
        .iter()
        .map(|device| device.layout.as_ref())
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

include!("user_sources.rs");
include!("users.rs");
include!("action_mode.rs");

include!("unpaired.rs");

include!("overrides.rs");

include!("rebinding.rs");

include!("rebinding_aliases.rs");

include!("conflicts.rs");

include!("persistence.rs");

include!("fixed.rs");

include!("action_events.rs");

include!("action_event_sources.rs");

include!("platform_users.rs");

include!("fixed_input.rs");

include!("haptics.rs");

mod contracts;
