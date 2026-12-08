use super::*;

#[test]
fn unavailable_world_view_returns_no_screen_point() {
    let view = UnavailableWorldView::new(16, 16);
    assert_eq!(view.screen_point([0.0, 0.0, 0.0]), None);
}
