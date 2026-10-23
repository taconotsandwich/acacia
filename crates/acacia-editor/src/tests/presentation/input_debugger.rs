use super::*;
use crate::play::{PlayInputAction, PlayInputHandler, PlayInputState, PlayInputUser};
use crate::session::EditorSession;
use std::sync::Arc;

#[test]
fn handler_rows_keep_subscription_order_below_the_action() {
    let mut snapshot = EditorSession::new().snapshot();
    snapshot.play_input_state = Arc::new(PlayInputState {
        users: vec![PlayInputUser::default()],
        actions: vec![PlayInputAction {
            map: "Gameplay".into(),
            action: "Jump".into(),
            handlers: vec![
                PlayInputHandler {
                    event: "Started".into(),
                    owner: "Z.Player".into(),
                    execution_order: 5,
                    method: "Z.Player.First".into(),
                    enabled: true,
                },
                PlayInputHandler {
                    event: "Started".into(),
                    owner: "A.Player".into(),
                    execution_order: 5,
                    method: "A.Player.Second".into(),
                    enabled: false,
                },
            ],
            ..Default::default()
        }],
        ..Default::default()
    });
    let rows = input_debugger_rows(&snapshot);
    assert_eq!(
        rows.iter()
            .map(|row| row.label.as_str())
            .collect::<Vec<_>>(),
        [
            "Control scheme",
            "Gameplay/Jump",
            "Z.Player.First",
            "A.Player.Second"
        ]
    );
    assert_eq!(rows[2].detail, "Z.Player · order 5");
    assert_eq!(rows[3].detail, "A.Player · order 5");
    assert_eq!(rows[2].value, "Enabled");
    assert_eq!(rows[3].value, "Disabled");
}

#[test]
fn trace_rows_show_event_time_device_value_and_timestamp() {
    let mut snapshot = EditorSession::new().snapshot();
    snapshot.play_input_state = Arc::new(PlayInputState {
        trace: vec![crate::play::PlayInputTraceEntry {
            user: 2,
            map: "Gameplay".into(),
            action: "Jump".into(),
            phase: "Canceled".into(),
            value: "Bool(false)".into(),
            device: Some(9),
            timestamp: 1.25,
            ..Default::default()
        }],
        ..Default::default()
    });
    let rows = input_trace_rows(&snapshot);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].section, "User 2");
    assert_eq!(rows[0].label, "Gameplay/Jump");
    assert_eq!(rows[0].value, "Canceled");
    assert_eq!(rows[0].detail, "1.250s · Device 9 · Bool(false)");
}
