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

#[test]
fn unavailable_world_view_gives_tools_a_ray_with_a_unit_direction() {
    let view = UnavailableWorldView::new(16, 16);
    let (_, direction) = view.ray_at(8.0, 8.0);
    assert_eq!(glam::Vec3::from_array(direction).length(), 1.0);
}
