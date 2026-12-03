use super::*;
#[test]
fn tree_drag_requires_vertical_threshold_and_releases_only_once() {
    let mut gesture = PointerGesture::default();
    gesture.transition(Event::Press, "row", [0.0, 0.0], true, Policy::TREE);
    assert_eq!(
        gesture.transition(Event::Move, "row", [30.0, 4.0], true, Policy::TREE),
        Effect::None
    );
    assert_eq!(
        gesture.transition(Event::Move, "row", [30.0, 5.0], true, Policy::TREE),
        Effect::Start
    );
    assert_eq!(
        gesture.transition(Event::Move, "row", [30.0, 7.0], true, Policy::TREE),
        Effect::Move
    );
    assert_eq!(
        gesture.transition(Event::Release, "row", [30.0, 7.0], true, Policy::TREE),
        Effect::Drop
    );
    assert_eq!(
        gesture.transition(Event::Release, "row", [30.0, 7.0], true, Policy::TREE),
        Effect::None
    );
}

#[test]
fn filtered_tree_can_select_but_cancelled_or_replaced_rows_cannot() {
    let mut gesture = PointerGesture::default();
    gesture.transition(Event::Press, "row", [0.0, 0.0], false, Policy::TREE);
    assert_eq!(
        gesture.transition(Event::Move, "row", [0.0, 50.0], false, Policy::TREE),
        Effect::None
    );
    assert_eq!(
        gesture.transition(Event::Release, "row", [0.0, 50.0], false, Policy::TREE),
        Effect::Click
    );
    for event in [Event::Move, Event::Release] {
        gesture.transition(Event::Press, "old", [0.0, 0.0], true, Policy::TREE);
        assert_eq!(
            gesture.transition(event, "new", [0.0, 50.0], true, Policy::TREE),
            Effect::Cancel
        );
        assert_eq!(
            gesture.transition(Event::Release, "new", [0.0, 50.0], true, Policy::TREE),
            Effect::None
        );
    }
    gesture.transition(Event::Press, "row", [0.0, 0.0], true, Policy::TREE);
    gesture.transition(Event::Cancel, "row", [0.0, 0.0], true, Policy::TREE);
    assert_eq!(
        gesture.transition(Event::Release, "row", [0.0, 0.0], true, Policy::TREE),
        Effect::None
    );
}

#[test]
fn docking_uses_both_axes_and_disable_cancels_an_active_drag() {
    let mut gesture = PointerGesture::default();
    gesture.transition(Event::Press, "panel", [1.0, 2.0], true, Policy::DOCK);
    assert_eq!(
        gesture.transition(Event::Move, "panel", [7.0, 2.0], true, Policy::DOCK),
        Effect::Start
    );
    assert_eq!(
        gesture.transition(Event::Move, "panel", [7.0, 2.0], false, Policy::DOCK),
        Effect::Cancel
    );
    assert_eq!(gesture.phase, Phase::Idle);
}

/// The threshold is a distance from where the press landed, not from the
/// origin of the space: a press far from it starts a drag only once the
/// pointer has moved past the threshold, in either direction.
#[test]
fn a_drag_starts_by_moving_away_from_the_press() {
    let mut gesture = PointerGesture::default();
    gesture.transition(Event::Press, "panel", [100.0, 40.0], true, Policy::DOCK);
    assert_eq!(
        gesture.transition(Event::Move, "panel", [104.0, 40.0], true, Policy::DOCK),
        Effect::None
    );
    assert_eq!(
        gesture.transition(Event::Move, "panel", [100.0, 44.0], true, Policy::DOCK),
        Effect::None
    );
    assert_eq!(
        gesture.transition(Event::Move, "panel", [94.0, 40.0], true, Policy::DOCK),
        Effect::Start
    );
}
