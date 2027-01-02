use crate::provider::{InputDeviceDescription, QueuedInputEvent};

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

pub(super) fn detect_and_update_scheme(events: &[QueuedInputEvent], input: &mut InputState) {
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
    app.add_resource(acacia_app::engine::TimeState::new().into_time());
    let mut input = InputState::new();
    input.add_provider(Box::new(MockProvider::with_devices(vec![InputDeviceDescription {
        id: InputDeviceId(50),
        layout: "Gamepad".into(),
        name: "Pad".to_string(),
        platform_user: None,
        controls: Vec::new(),
    }])));
    app.add_resource(input.into_input());
    app.add_resource(PendingInputProviders(vec![Box::new(
        MockProvider::with_keyboard_and_mouse(),
    )]));
    app.add_event::<crate::InputDeviceChange>();
    app.add_event::<ControlSchemeChanged>();
    app.add_event::<InputUnpairedDeviceUse>();
    app.add_event::<crate::InputRebindFinished>();
    app.add_event::<crate::ActionEvent>();
    app.add_system(Phase::EarlyUpdate, input_poll);

    app.update();

    let input_res = app.world.resource::<Input>();
    let input = InputState::of(&input_res);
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

include!("held_buttons.rs");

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

include!("processor_overrides.rs");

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

include!("triggers.rs");

mod contracts;

#[test]
fn frame_routing_routes_space_to_jump_across_five_frames_leaving_unrelated_idle() {
    use crate::types::ActionPhase;

    let config = crate::config::InputConfig::from_asset_toml(
        r#"
log_capacity = 64
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Jump]
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Space"
[maps.Gameplay.actions.Unrelated]
type = "Button"
[[maps.Gameplay.actions.Unrelated.bindings]]
path = "Keyboard/KeyK"
"#,
    )
    .unwrap();
    let mut input = crate::tests::resource_from_asset(&config).unwrap();
    let jump = input.action_maps.action_id("Gameplay/Jump").unwrap();
    let unrelated = input.action_maps.action_id("Gameplay/Unrelated").unwrap();

    // Frames 1..=5: idle on 1, press Space on 2..=3, release on 4..=5.
    let mut jump_phases = Vec::new();
    let mut jump_events = Vec::new();
    let mut unrelated_phases = Vec::new();
    let mut unrelated_event_count = 0usize;
    for (frame, held) in [(1_u64, false), (2, true), (3, true), (4, false), (5, false)] {
        if held {
            input.drive_keyboard_held(&["Space"]);
        } else {
            input.drive_keyboard_held::<&str>(&[]);
        }
        input.resolve_current_raw_state(1.0 / 60.0);
        let state = input.primary();
        let jump_phase = state
            .pending_action_events
            .iter()
            .rev()
            .find(|e| e.action_id == jump)
            .map(|e| e.phase)
            .unwrap_or(if state.intent_log.is_pressed(jump) {
                ActionPhase::Performed
            } else {
                ActionPhase::Waiting
            });
        jump_phases.push(jump_phase);
        for event in state.pending_action_events.iter().filter(|e| e.action_id == jump) {
            jump_events.push((frame, event.phase));
        }
        let unrelated_phase = if state.intent_log.is_pressed(unrelated) {
            ActionPhase::Performed
        } else {
            ActionPhase::Waiting
        };
        unrelated_phases.push(unrelated_phase);
        unrelated_event_count += state
            .pending_action_events
            .iter()
            .filter(|e| e.action_id == unrelated)
            .count();
    }

    assert_eq!(
        jump_phases,
        vec![
            ActionPhase::Waiting,
            ActionPhase::Performed,
            ActionPhase::Performed,
            ActionPhase::Canceled,
            ActionPhase::Waiting,
        ]
    );
    assert_eq!(
        jump_events,
        vec![
            (2, ActionPhase::Started),
            (2, ActionPhase::Performed),
            (4, ActionPhase::Canceled),
        ]
    );
    assert_eq!(unrelated_event_count, 0);
    assert!(
        unrelated_phases.iter().all(|&p| p == ActionPhase::Waiting),
        "unrelated binding must stay idle across all 5 frames: {unrelated_phases:?}"
    );
}
