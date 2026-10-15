use super::*;

#[test]
fn selection_refresh_does_not_scroll_and_new_rows_respect_the_reader() {
    let mut state = FollowScroll::default();
    assert_eq!(
        state.transition(Event::Rows, 20, 0.0, 100.0, 400.0),
        Some(-300.0)
    );
    assert_eq!(
        state.transition(Event::Rows, 20, -300.0, 100.0, 400.0),
        None
    );
    state.transition(Event::Scrolled, 20, -100.0, 100.0, 400.0);
    assert_eq!(
        state.transition(Event::Rows, 21, -100.0, 100.0, 420.0),
        None
    );
    state.transition(Event::Scrolled, 21, -317.0, 100.0, 420.0);
    assert_eq!(
        state.transition(Event::Rows, 22, -317.0, 100.0, 440.0),
        Some(-340.0)
    );
}

#[test]
fn short_lists_follow_when_they_grow_beyond_the_viewport() {
    let mut state = FollowScroll::default();
    state.transition(Event::Scrolled, 2, 0.0, 100.0, 40.0);
    assert!(state.pinned);
    assert_eq!(
        state.transition(Event::Rows, 6, 0.0, 100.0, 120.0),
        Some(-20.0)
    );
    assert_eq!(
        state.transition(Event::Geometry, 6, -20.0, 80.0, 120.0),
        Some(-40.0)
    );
}
