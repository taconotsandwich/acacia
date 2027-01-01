fn capture(log: &IntentLog, ids: &[ActionId], frame: u64, time: f64) -> FrameInput {
    let events = ids
        .iter()
        .flat_map(|id| log.read_history(*id, time, f64::INFINITY))
        .filter(|intent| intent.frame == frame)
        .map(|intent| crate::plugin::ActionPhaseEvent {
            device: None,
            order: 0,
            action_id: intent.action_id,
            phase: intent.phase,
            value: intent.value,
            timestamp: intent.timestamp,
            frame: intent.frame,
        })
        .collect::<Vec<_>>();
    super::capture(log, ids, &events, frame, time)
}

use super::*;
use acacia_core::Vector2;

#[test]
fn capture_started_action() {
    let action_id = ActionId(1);
    let mut log = IntentLog::new(16);
    log.push(InputIntent {
        action_id,
        phase: ActionPhase::Started,
        value: InputValue::Button(true),
        timestamp: 1.0,
        frame: 10,
        ..Default::default()
    });

    let fi = capture(&log, &[action_id], 10, 1.0);
    assert_eq!(fi.frame, 10);
    assert_eq!(fi.timestamp, 1.0);
    assert_eq!(fi.actions.len(), 1);
    assert_eq!(fi.actions[0].phase, ActionPhase::Started);
    assert_eq!(fi.actions[0].value, InputValue::Button(true));
}

#[test]
fn capture_no_entries_has_no_phase_changes() {
    let action_id = ActionId(99);
    let log = IntentLog::new(16);

    let fi = capture(&log, &[action_id], 1, 0.0);
    assert!(fi.actions.is_empty());
}

#[test]
fn capture_performed_action() {
    let action_id = ActionId(2);
    let mut log = IntentLog::new(16);
    log.push(InputIntent {
        action_id,
        phase: ActionPhase::Started,
        value: InputValue::Button(true),
        timestamp: 1.0,
        frame: 5,
        ..Default::default()
    });
    log.push(InputIntent {
        action_id,
        phase: ActionPhase::Performed,
        value: InputValue::Button(true),
        timestamp: 2.0,
        frame: 6,
        ..Default::default()
    });

    let fi = capture(&log, &[action_id], 6, 2.0);
    assert_eq!(fi.actions[0].phase, ActionPhase::Performed);
}

#[test]
fn capture_canceled_action() {
    let action_id = ActionId(3);
    let mut log = IntentLog::new(16);
    log.push(InputIntent {
        action_id,
        phase: ActionPhase::Started,
        value: InputValue::Button(true),
        timestamp: 1.0,
        frame: 5,
        ..Default::default()
    });
    log.push(InputIntent {
        action_id,
        phase: ActionPhase::Canceled,
        value: InputValue::Button(false),
        timestamp: 2.0,
        frame: 6,
        ..Default::default()
    });

    let fi = capture(&log, &[action_id], 6, 2.0);
    assert_eq!(fi.actions[0].phase, ActionPhase::Canceled);
}

#[test]
fn inject_pushes_intents_to_log() {
    let action_id = ActionId(10);
    let fi = FrameInput {
        delta_actions: Vec::new(),
        actuated: Vec::new(),
        frame: 3,
        timestamp: 0.5,
        actions: vec![FrameActionState {
            action_id,
            phase: ActionPhase::Started,
            value: InputValue::Button(true),
        }],
    };

    let mut log = IntentLog::new(16);
    inject(&fi, &mut log);

    assert!(log.was_pressed_this_frame(action_id, 3));
}

#[test]
fn inject_skips_waiting_phase() {
    let action_id = ActionId(20);
    let fi = FrameInput {
        delta_actions: Vec::new(),
        actuated: Vec::new(),
        frame: 1,
        timestamp: 0.1,
        actions: vec![FrameActionState {
            action_id,
            phase: ActionPhase::Waiting,
            value: InputValue::default(),
        }],
    };

    let mut log = IntentLog::new(16);
    inject(&fi, &mut log);

    assert!(!log.is_pressed(action_id));
    assert!(!log.was_pressed_this_frame(action_id, 1));
}

#[test]
fn round_trip_capture_serialize_inject_query() {
    let action_id = ActionId(42);
    let mut log = IntentLog::new(16);
    log.push(InputIntent {
        action_id,
        phase: ActionPhase::Started,
        value: InputValue::Axis(0.8),
        timestamp: 5.0,
        frame: 100,
        ..Default::default()
    });

    let fi = capture(&log, &[action_id], 100, 5.0);
    let json = serde_json::to_string(&fi).expect("serialize");
    let fi2: FrameInput = serde_json::from_str(&json).expect("deserialize");

    let mut log2 = IntentLog::new(16);
    inject(&fi2, &mut log2);

    assert!(log2.was_pressed_this_frame(action_id, 100));
    assert_eq!(log2.current_value(action_id), InputValue::Axis(0.8));
}

#[test]
fn held_button_has_no_phase_entry_after_the_press_frame() {
    let action = ActionId(1);
    let mut log = IntentLog::new(16);
    for phase in [ActionPhase::Started, ActionPhase::Performed] {
        log.push(InputIntent {
            action_id: action,
            phase,
            value: InputValue::Button(true),
            timestamp: 0.1,
            frame: 1,
            ..Default::default()
        });
    }
    let frame = capture(&log, &[action], 2, 0.2);
    assert!(frame.actions.is_empty());
    assert!(log.is_pressed(action));
}

#[test]
fn injecting_a_held_only_snapshot_retains_its_phase_without_history() {
    let action = ActionId(71);
    let frame = FrameInput {
        delta_actions: Vec::new(),
        frame: 1,
        timestamp: 0.125,
        actions: vec![],
        actuated: vec![FrameActionState {
            action_id: action,
            phase: ActionPhase::Started,
            value: InputValue::Button(true),
        }],
    };
    let mut log = IntentLog::new(16);
    inject(&frame, &mut log);
    assert!(log.is_pressed(action));
    assert_eq!(log.current_phase(action), ActionPhase::Started);
    assert!(log.read_history(action, 0.125, 1.0).is_empty());
    let captured = super::capture(&log, &[action], &[], 2, 0.25);
    assert_eq!(captured.actuated, frame.actuated);
    assert!(captured.actions.is_empty());
}

#[test]
fn injecting_a_canceled_typed_value_restores_neutral_state() {
    let action = ActionId(72);
    let frame = FrameInput {
        delta_actions: Vec::new(),
        frame: 1,
        timestamp: 0.125,
        actuated: vec![],
        actions: vec![FrameActionState {
            action_id: action,
            phase: ActionPhase::Canceled,
            value: InputValue::Vector2(Vector2::new(0.5, 0.25)),
        }],
    };
    let mut log = IntentLog::new(16);
    inject(&frame, &mut log);
    assert!(!log.is_pressed(action));
    assert_eq!(log.current_value(action), InputValue::Vector2(Vector2::ZERO));
    assert_eq!(log.current_phase(action), ActionPhase::Canceled);
}
