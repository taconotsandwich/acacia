use super::*;

#[test]
fn touch_move_reports_finger_delta() {
    let mut events = Vec::new();
    emit_touch_control_events(
        2,
        TouchKind::Moved,
        [15.0, 22.0],
        [10.0, 30.0],
        None,
        |path, value| events.push((path, value)),
    );
    assert!(events.contains(&(
        "TouchScreen/Finger2/Delta",
        ActionValue::Vector2([5.0, -8.0])
    )));
    assert!(events.contains(&(
        "TouchScreen/Finger2/Position",
        ActionValue::Vector2([15.0, 22.0])
    )));
}
