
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
    // No CursorMoved has arrived yet for this window; without a position
    // there is nowhere to anchor a synthetic PointerScrolled, so let
    // Slint's default (no-op) routing handle it instead of guessing.
    assert_eq!(
        decide_wheel_action(WheelPhase::Started, 0.0, -60.0, None),
        WheelAction::Propagate
    );
}

#[test]
fn moved_always_propagates() {
    // A genuine touchpad gesture's Moved events already reach Flickable
    // and move the viewport through Slint's normal routing.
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
    // Cancelled is already the phase-agnostic path Flickable itself
    // handles like a Moved tick (see the module doc comment); intercepting
    // it too would double-apply the same delta.
    assert_eq!(
        decide_wheel_action(WheelPhase::Cancelled, 0.0, -60.0, Some((5.0, 5.0))),
        WheelAction::Propagate
    );
}
