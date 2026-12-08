use acacia_core::Aabb2D;
use glam::{Vec2, Vec3};

use super::GizmoCamera;

#[test]
fn flat_project_onto_axis_projects_cursor_relative_to_origin() {
    let flat = GizmoCamera::Flat {
        rect: Aabb2D::new(Vec2::splat(-20.0), Vec2::splat(20.0)),
        width: 100,
        height: 100,
    };
    let projected = flat.project_onto_axis(25.0, 50.0, Vec3::new(10.0, 5.0, 0.0), Vec3::X);
    assert!(
        (projected - Vec3::new(-10.0, 5.0, 0.0)).length() < 1e-4,
        "{projected:?}"
    );
}
