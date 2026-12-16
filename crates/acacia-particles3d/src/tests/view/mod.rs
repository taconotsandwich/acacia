use super::*;
use acacia_render3d::ProjectionType;
use glam::Quat;

fn test_camera() -> Camera3D {
    Camera3D {
        projection_type: ProjectionType::Perspective {
            fov_y: std::f32::consts::FRAC_PI_3,
            aspect: 1.0,
            near: 0.1,
            far: 100.0,
        },
        ..Default::default()
    }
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
    let xf = WorldTransform3D {
        position: Vec3::ZERO,
        rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        scale: Vec3::ONE,
    };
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
