pub(super) fn transition(
    state: crate::FollowScrollState,
    event: crate::FollowScrollEvent,
    rows: i32,
    offset: f32,
    visible: f32,
    content: f32,
) -> crate::FollowScrollResult {
    use acacia_ui_controls::follow_scroll::{Event, FollowScroll};
    let mut state = FollowScroll {
        pinned: state.pinned,
        rows: state.rows.max(0) as usize,
    };
    let event = match event {
        crate::FollowScrollEvent::Rows => Event::Rows,
        crate::FollowScrollEvent::Scrolled => Event::Scrolled,
        _ => Event::Geometry,
    };
    let target = state.transition(event, rows.max(0) as usize, offset, visible, content);
    crate::FollowScrollResult {
        state: crate::FollowScrollState {
            pinned: state.pinned,
            rows: state.rows as i32,
        },
        scroll: target.is_some(),
        offset: target.unwrap_or(offset),
    }
}
