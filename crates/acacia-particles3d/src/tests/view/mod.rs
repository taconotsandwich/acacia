use super::*;
use acacia_render3d::{CameraLens, ProjectionType};
use glam::Quat;

fn test_camera() -> Camera3D {
    Camera3D::default()
        .with_projection_type(ProjectionType::Perspective)
        .with_aspect(1.0)
        .unwrap()
        .with_lens(
            CameraLens::default()
                .with_field_of_view(std::f32::consts::FRAC_PI_3)
                .with_near_clip(0.1)
                .with_far_clip(100.0),
        )
        .unwrap()
}

#[test]
fn build_view_uniform_identity_camera_basis() {
    // Identity transform: right = +X, up = +Y.
    let cam = test_camera();
    let xf = WorldTransform3D::identity();
    let u = build_view_uniform(&cam, &xf);
    assert!((u.camera_right[0] - 1.0).abs() < 1e-5);
    assert!(u.camera_right[1].abs() < 1e-5);
    assert!(u.camera_up[1] - 1.0 < 1e-5);
    assert!(u.camera_up[0].abs() < 1e-5);
}

#[test]
fn build_view_uniform_rotated_camera_basis() {
    // Rotate the camera 90 deg about +Y: world right (+X) maps to -Z.
    let cam = test_camera();
    let xf = acacia_ecs::engine::world_transform_3d(
        Vec3::ZERO,
        Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        Vec3::ONE,
    );
    let u = build_view_uniform(&cam, &xf);
    // right = rot * X = (0, 0, -1).
    assert!(u.camera_right[0].abs() < 1e-5, "right.x");
    assert!((u.camera_right[2] + 1.0).abs() < 1e-5, "right.z");
    // up unchanged (still +Y).
    assert!((u.camera_up[1] - 1.0).abs() < 1e-5, "up.y");
}

#[test]
fn view_uniform_params_are_reserved_zero() {
    // Per-emitter draw settings live in each emitter's draw uniform; the view
    // uniform's params stay zero so no emitter's stretch leaks into another.
    let u = build_view_uniform(&test_camera(), &WorldTransform3D::identity());
    assert_eq!(u.params, [0.0; 4]);
}
