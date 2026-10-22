use acacia_input::context::*;
use acacia_input::control_path::*;
use acacia_input::intent_log::*;
use acacia_input::plugin::*;
use acacia_input::provider::*;
use acacia_input::snapshot::*;
use acacia_input::types::*;

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn setup_test_input() -> InputResource {
    let toml_str = r#"
[input]
log_capacity = 120

[input.schemes]
KeyboardMouse = { requires = ["Keyboard", "Mouse"], default = true }
Gamepad = { requires = ["Gamepad"] }
"#;
    let config = acacia_input::config::InputConfig::from_toml(toml_str).unwrap();
    let mut input = InputResource::with_config(&config).unwrap();
    assert!(input.action_maps.maps.is_empty());
    let asset = acacia_input::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Jump]
type = "Button"

[[maps.Gameplay.actions.Jump.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/Space"

[[maps.Gameplay.actions.Jump.bindings]]
scheme = "Gamepad"
path = "Gamepad/South"

[maps.Gameplay.actions.Move]
type = "Vector2"

[[maps.Gameplay.actions.Move.bindings]]
scheme = "KeyboardMouse"
composite = "Directions"
parts = { up = "Keyboard/W", down = "Keyboard/S", left = "Keyboard/A", right = "Keyboard/D" }

[[maps.Gameplay.actions.Move.bindings]]
scheme = "Gamepad"
path = "Gamepad/LeftStick"
processors = ["Deadzone(0.15)", "Clamp(1.0)"]
"#,
    )
    .unwrap();
    let prepared = input.prepare_asset_maps("fixture", &asset).unwrap();
    input.apply_prepared_asset_maps(prepared);

    input.set_scheme("KeyboardMouse").unwrap();

    input
        .context_stack
        .push(InputContextDescriptor {
            name: "Gameplay".to_string(),
            priority: 0,
            map: "Gameplay".to_string(),
            blocking: acacia_input::InputBlocking::None,
        })
        .expect("input context should fit");

    input
}

fn tick(input: &mut InputResource, events: Vec<RawInputEvent>) {
    input.frame += 1;
    input.time += 1.0 / 60.0;
    input.raw_state.begin_frame();

    for event in &events {
        acacia_input::plugin::process_raw_event(event, &mut input.raw_state, &mut input.interner);
    }

    let active_maps_owned: Vec<String> = input
        .context_stack
        .active_maps()
        .iter()
        .map(|s| s.to_string())
        .collect();
    let active_map_refs: Vec<&str> = active_maps_owned.iter().map(|s| s.as_str()).collect();

    acacia_input::mapping::resolve_bindings(
        &input.action_maps,
        &active_map_refs,
        &input.raw_state,
        &input.interner,
        &mut input.intent_log,
        &mut input.accessibility,
        input.time,
        input.frame,
        &mut input.prev_values,
        &mut input.pending_action_events,
        &mut input.interaction_states,
        1.0 / 60.0,
    );
}

// ---------------------------------------------------------------------------
// Test 1: Spacebar press -> was_pressed_this_frame true, then false
// ---------------------------------------------------------------------------

#[test]
fn spacebar_press_was_pressed_this_frame() {
    let mut input = setup_test_input();
    let jump_id = input.action_maps.action_id("Gameplay/Jump").unwrap();

    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".to_string(),
            value: ActionValue::Bool(true),
        }],
    );

    assert!(
        input
            .intent_log
            .was_pressed_this_frame(jump_id, input.frame),
        "Jump should be pressed on the first frame after Keyboard/Space press"
    );

    tick(&mut input, vec![]);

    assert!(
        !input
            .intent_log
            .was_pressed_this_frame(jump_id, input.frame),
        "Jump should not appear as newly pressed on the second frame"
    );
}

// ---------------------------------------------------------------------------
// Test 2: Hold ~500ms -> is_pressed true, release -> was_released_this_frame
// ---------------------------------------------------------------------------

#[test]
fn hold_and_release() {
    let mut input = setup_test_input();
    let jump_id = input.action_maps.action_id("Gameplay/Jump").unwrap();

    // Press
    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".to_string(),
            value: ActionValue::Bool(true),
        }],
    );

    // Hold for 29 more frames (30 total @ 60fps ~= 0.5s)
    for _ in 0..29 {
        tick(&mut input, vec![]);
    }

    assert!(
        input.intent_log.is_pressed(jump_id),
        "Jump should still be pressed after holding for 30 frames"
    );

    let duration = input.intent_log.phase_duration(jump_id, input.time);
    assert!(
        duration > 0.4 && duration < 0.6,
        "Expected hold duration ~0.5s, got {duration}"
    );

    // Release
    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".to_string(),
            value: ActionValue::Bool(false),
        }],
    );

    assert!(
        input
            .intent_log
            .was_released_this_frame(jump_id, input.frame),
        "Jump should register as released on the frame the key is released"
    );
    assert!(
        !input.intent_log.is_pressed(jump_id),
        "Jump should not be pressed after release"
    );
}

// ---------------------------------------------------------------------------
// Test 3: Modal context blocks gameplay, pop restores
// ---------------------------------------------------------------------------

#[test]
fn modal_context_blocks_gameplay() {
    let mut input = setup_test_input();
    let jump_id = input.action_maps.action_id("Gameplay/Jump").unwrap();

    // Push a high-priority modal UI context
    let ui_ctx = input
        .context_stack
        .push(InputContextDescriptor {
            name: "PauseMenu".to_string(),
            priority: 50,
            map: "UI".to_string(),
            blocking: acacia_input::InputBlocking::All,
        })
        .expect("input context should fit");

    // Press space - Gameplay context is blocked by the modal UI context
    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".to_string(),
            value: ActionValue::Bool(true),
        }],
    );

    assert!(
        !input
            .intent_log
            .was_pressed_this_frame(jump_id, input.frame),
        "Gameplay Jump should be blocked by modal UI context"
    );

    // Pop the modal context
    input.context_stack.pop(ui_ctx.id);

    // Release and re-press
    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".to_string(),
            value: ActionValue::Bool(false),
        }],
    );
    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".to_string(),
            value: ActionValue::Bool(true),
        }],
    );

    assert!(
        input
            .intent_log
            .was_pressed_this_frame(jump_id, input.frame),
        "Gameplay Jump should resume after modal context is popped"
    );
}

// ---------------------------------------------------------------------------
// Test 4: FrameInput round-trip (capture -> serialize -> deserialize -> inject)
// ---------------------------------------------------------------------------

#[test]
fn frame_input_round_trip() {
    let mut input = setup_test_input();
    let jump_id = input.action_maps.action_id("Gameplay/Jump").unwrap();
    let move_id = input.action_maps.action_id("Gameplay/Move").unwrap();

    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".to_string(),
            value: ActionValue::Bool(true),
        }],
    );

    let action_ids = vec![jump_id, move_id];
    let snapshot = capture(
        &input.intent_log,
        &action_ids,
        &input.pending_action_events,
        input.frame,
        input.time,
    );

    let json = serde_json::to_string(&snapshot).unwrap();
    let restored: FrameInput = serde_json::from_str(&json).unwrap();
    assert_eq!(snapshot, restored);

    let mut fresh_log = IntentLog::new(120);
    inject(&restored, &mut fresh_log);

    assert!(
        fresh_log.is_pressed(jump_id),
        "Jump should be pressed in the fresh log after injection"
    );
}

// ---------------------------------------------------------------------------
// Test 5: insta snapshots
// ---------------------------------------------------------------------------

#[test]
fn intent_log_snapshot() {
    let mut input = setup_test_input();

    // Press, hold, release, press sequence
    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".to_string(),
            value: ActionValue::Bool(true),
        }],
    );
    tick(&mut input, vec![]);
    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".to_string(),
            value: ActionValue::Bool(false),
        }],
    );
    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".to_string(),
            value: ActionValue::Bool(true),
        }],
    );

    let jump_id = input.action_maps.action_id("Gameplay/Jump").unwrap();
    let history = input.intent_log.read_history(jump_id, input.time, 10.0);

    // Replace the raw action_id integer (non-deterministic, depends on HashMap
    // iteration order during config build) with a stable placeholder so the
    // snapshot is reproducible across runs.
    #[derive(Debug)]
    #[allow(dead_code)]
    struct StableIntent {
        action_name: &'static str,
        phase: ActionPhase,
        value: ActionValue,
        frame: u64,
    }
    let stable: Vec<StableIntent> = history
        .into_iter()
        .map(|i| StableIntent {
            action_name: "Jump",
            phase: i.phase,
            value: i.value,
            frame: i.frame,
        })
        .collect();
    insta::assert_debug_snapshot!(stable);
}

#[test]
fn frame_input_snapshot() {
    let mut input = setup_test_input();
    let jump_id = input.action_maps.action_id("Gameplay/Jump").unwrap();
    let move_id = input.action_maps.action_id("Gameplay/Move").unwrap();

    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".to_string(),
            value: ActionValue::Bool(true),
        }],
    );

    let action_ids = vec![jump_id, move_id];
    let snapshot = capture(
        &input.intent_log,
        &action_ids,
        &input.pending_action_events,
        input.frame,
        input.time,
    );

    // Replace raw action_id integers with stable string names so the snapshot
    // doesn't depend on HashMap iteration order in config.build().
    #[derive(serde::Serialize)]
    struct StableAction {
        action_name: &'static str,
        phase: ActionPhase,
        value: ActionValue,
    }
    #[derive(serde::Serialize)]
    struct StableFrame {
        frame: u64,
        timestamp: f64,
        actions: Vec<StableAction>,
    }
    let stable = StableFrame {
        frame: snapshot.frame,
        timestamp: snapshot.timestamp,
        actions: snapshot
            .actions
            .iter()
            .map(|a| {
                let name = if a.action_id == jump_id {
                    "Jump"
                } else if a.action_id == move_id {
                    "Move"
                } else {
                    "Unknown"
                };
                StableAction {
                    action_name: name,
                    phase: a.phase,
                    value: a.value.clone(),
                }
            })
            .collect(),
    };
    insta::assert_json_snapshot!(stable);
}

// ---------------------------------------------------------------------------
// Test 6: Failure modes
// ---------------------------------------------------------------------------

#[test]
fn unbound_action_returns_default() {
    let mut input = setup_test_input();
    let unbound_id = ActionId(999);

    tick(&mut input, vec![]);

    assert!(
        !input
            .intent_log
            .was_pressed_this_frame(unbound_id, input.frame),
        "Unbound action should never report pressed"
    );
    assert_eq!(
        input.intent_log.current_value(unbound_id),
        ActionValue::default(),
        "Unbound action should return default value"
    );
}

#[test]
fn duplicate_priority_is_lifo() {
    let mut input = setup_test_input();

    let _ctx1 = input
        .context_stack
        .push(InputContextDescriptor {
            name: "First".to_string(),
            priority: 10,
            map: "Gameplay".to_string(),
            blocking: acacia_input::InputBlocking::None,
        })
        .expect("input context should fit");
    let _ctx2 = input
        .context_stack
        .push(InputContextDescriptor {
            name: "Second".to_string(),
            priority: 10,
            map: "Gameplay".to_string(),
            blocking: acacia_input::InputBlocking::None,
        })
        .expect("input context should fit");

    let names: Vec<&str> = input
        .context_stack
        .iter()
        .map(|c| c.descriptor.name.as_str())
        .collect();

    let second_idx = names.iter().position(|n| *n == "Second").unwrap();
    let first_idx = names.iter().position(|n| *n == "First").unwrap();
    assert!(
        second_idx < first_idx,
        "LIFO: Second (pushed last) should appear before First in iteration; \
         got Second at {second_idx}, First at {first_idx}"
    );
}

// ---------------------------------------------------------------------------
// Test 10: FIFO ordering of press/release/press events
// ---------------------------------------------------------------------------

#[test]
fn input_fifo_ordering() {
    let mut input = setup_test_input();
    let jump_id = input.action_maps.action_id("Gameplay/Jump").unwrap();

    // Frame 1: press Space -> Started
    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".to_string(),
            value: ActionValue::Bool(true),
        }],
    );
    let frame_press = input.frame;

    // Frame 2: release Space -> Canceled
    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".to_string(),
            value: ActionValue::Bool(false),
        }],
    );
    let frame_release = input.frame;

    // Frame 3: press Space again -> Started
    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".to_string(),
            value: ActionValue::Bool(true),
        }],
    );
    let frame_repress = input.frame;

    let history = input.intent_log.read_history(jump_id, input.time, 10.0);

    assert_eq!(
        history
            .iter()
            .map(|intent| (intent.phase, intent.frame))
            .collect::<Vec<_>>(),
        vec![
            (ActionPhase::Started, frame_press),
            (ActionPhase::Performed, frame_press),
            (ActionPhase::Canceled, frame_release),
            (ActionPhase::Started, frame_repress),
            (ActionPhase::Performed, frame_repress),
        ],
        "phase events retain their order, including performance on each press"
    );

    // Frames must be strictly increasing in chronological order.
    assert!(
        frame_press < frame_release && frame_release < frame_repress,
        "frames must be in chronological order: {frame_press} < {frame_release} < {frame_repress}"
    );
}

#[test]
fn independent_history_readers_each_observe_the_full_press() {
    let mut input = setup_test_input();
    let jump = input.action_maps.action_id("Gameplay/Jump").unwrap();
    tick(
        &mut input,
        vec![RawInputEvent {
            device_id: DeviceId(0),
            control_path: "Keyboard/Space".into(),
            value: ActionValue::Bool(true),
        }],
    );
    let first = input.intent_log.read_history(jump, input.time, 1.0);
    let second = input.intent_log.read_history(jump, input.time, 1.0);
    assert_eq!(first, second);
    assert_eq!(
        first.iter().map(|intent| intent.phase).collect::<Vec<_>>(),
        vec![ActionPhase::Started, ActionPhase::Performed]
    );
    assert!(input.intent_log.is_pressed(jump));
}
