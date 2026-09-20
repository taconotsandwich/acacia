use super::*;

#[test]
fn started_with_nonzero_delta_and_known_cursor_dispatches() {
    let action = decide_wheel_action(WheelPhase::Started, 0.0, -60.0, Some((12.0, 34.0)));
    assert_eq!(
        action,
        WheelAction::Dispatch {
            position: (12.0, 34.0),
            delta_x: 0.0,
            delta_y: -60.0,
        }
    );
}

#[test]
fn started_with_zero_delta_propagates() {
    assert_eq!(
        decide_wheel_action(WheelPhase::Started, 0.0, 0.0, Some((0.0, 0.0))),
        WheelAction::Propagate
    );
}

#[test]
fn started_with_no_known_cursor_propagates() {
    assert_eq!(
        decide_wheel_action(WheelPhase::Started, 0.0, -60.0, None),
        WheelAction::Propagate
    );
}

#[test]
fn moved_always_propagates() {
    assert_eq!(
        decide_wheel_action(WheelPhase::Moved, 0.0, -12.0, Some((5.0, 5.0))),
        WheelAction::Propagate
    );
}

#[test]
fn ended_always_propagates() {
    assert_eq!(
        decide_wheel_action(WheelPhase::Ended, 0.0, 0.0, Some((5.0, 5.0))),
        WheelAction::Propagate
    );
}

#[test]
fn cancelled_always_propagates() {
    assert_eq!(
        decide_wheel_action(WheelPhase::Cancelled, 0.0, -60.0, Some((5.0, 5.0))),
        WheelAction::Propagate
    );
}
