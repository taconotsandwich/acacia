use super::*;
use acacia_core::Vector2;

#[test]
fn touch_move_reports_finger_delta() {
    let mut events = Vec::new();
    emit_touch_control_events(2, TouchKind::Moved, [15.0, 22.0], [10.0, 30.0], None, |path, value| {
        events.push((path, value))
    });
    assert!(events.contains(&(
        "TouchScreen/Finger2/Delta",
        InputValue::Vector2(Vector2::new(5.0, -8.0))
    )));
    assert!(events.contains(&(
        "TouchScreen/Finger2/Position",
        InputValue::Vector2(Vector2::new(15.0, 22.0))
    )));
}
