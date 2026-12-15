use super::*;

#[test]
fn unavailable_world_view_returns_no_screen_point() {
    let view = UnavailableWorldView::new(16, 16);
    assert_eq!(view.screen_point([0.0, 0.0, 0.0]), None);
}

#[test]
fn unavailable_world_view_refuses_a_capture_and_names_the_missing_package() {
    let view = UnavailableWorldView::new(16, 16);
    let err = view.read_presented_frame().unwrap_err();
    assert!(matches!(err, super::super::WorldViewError::CaptureRequiresRendering3d));
    assert_eq!(
        err.to_string(),
        "viewport capture requires the rendering3d editor package"
    );
}
