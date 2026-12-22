use acacia_core::Rect;
use glam::{Vec2, Vec3};

use super::GizmoCamera;

#[test]
fn flat_project_onto_axis_projects_cursor_relative_to_origin() {
    let flat = GizmoCamera::Flat {
        rect: Rect::from_min_max(Vec2::splat(-20.0), Vec2::splat(20.0)),
        width: 100,
        height: 100,
        scale_factor: 1.0,
    };
    let projected = flat.project_onto_axis(25.0, 50.0, Vec3::new(10.0, 5.0, 0.0), Vec3::X);
    assert!(
        (projected - Vec3::new(-10.0, 5.0, 0.0)).length() < 1e-4,
        "{projected:?}"
    );
}

#[test]
fn gizmo_sizes_follow_the_window_scale_factor() {
    let flat = |scale_factor| GizmoCamera::Flat {
        rect: Rect::from_min_max(Vec2::splat(-20.0), Vec2::splat(20.0)),
        width: 100,
        height: 100,
        scale_factor,
    };
    assert_eq!(flat(2.0).to_camera_view(None).scale_factor, 2.0);
    assert_eq!(
        flat(2.0).screen_scale(Vec3::ZERO),
        2.0 * flat(1.0).screen_scale(Vec3::ZERO)
    );

    let perspective = GizmoCamera::Perspective {
        eye: [0.0, 4.0, 4.0],
        target: [0.0, 0.0, 0.0],
        fov: std::f64::consts::FRAC_PI_4,
        width: 100,
        height: 100,
        scale_factor: 1.5,
    };
    assert_eq!(perspective.to_camera_view(None).scale_factor, 1.5);
    assert_eq!(perspective.to_camera_view(Some(glam::Mat4::IDENTITY)).scale_factor, 1.5);
}
