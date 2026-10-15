use super::*;
use crate::WindowId;

#[test]
fn translates_across_window_origins_and_display_scales() {
    let source = WindowState {
        id: WindowId(1),
        desktop_origin: Some([-800, 400]),
        scale_factor: 2.0,
        ..Default::default()
    };
    let target = WindowState {
        desktop_origin: Some([200, 100]),
        scale_factor: 1.25,
        ..Default::default()
    };
    assert_eq!(
        source.point_to(&target, [600.0, 100.0]),
        Some([160.0, 400.0])
    );
    assert_eq!(
        target.point_to(&source, [160.0, 400.0]),
        Some([600.0, 100.0])
    );
}

#[test]
fn unavailable_desktop_coordinates_never_become_zero_offsets() {
    let source = WindowState {
        id: WindowId(1),
        ..Default::default()
    };
    let target = WindowState::default();
    assert_eq!(source.point_to(&target, [10.0, 20.0]), None);
    assert_eq!(source.point_to(&source, [10.0, 20.0]), Some([10.0, 20.0]));
    assert_eq!(source.point_to(&source, [f32::NAN, 0.0]), None);
}
