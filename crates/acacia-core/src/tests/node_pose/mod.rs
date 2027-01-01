use super::*;

#[test]
fn node_pose_2d_scales_then_rotates_then_moves() {
    assert_eq!(NodePose2D::default(), NodePose2D::IDENTITY);
    let pose = NodePose2D::new(
        Vector2::new(3.0, -4.0),
        core::f32::consts::FRAC_PI_2,
        Vector2::new(2.0, 3.0),
    );
    let transformed = Vector2::UNIT_X.transform(pose.to_matrix());
    assert!((transformed - Vector2::new(3.0, -2.0)).length() < 1e-5);
}

#[test]
fn node_pose_3d_identity_and_matrix_round_trip() {
    assert_eq!(NodePose3D::default(), NodePose3D::IDENTITY);
    let pose = NodePose3D::new(
        Vector3::new(1.0, 2.0, 3.0),
        Quaternion::create_from_axis_angle(Vector3::UNIT_Y, core::f32::consts::FRAC_PI_2),
        Vector3::new(2.0, 3.0, 4.0),
    );
    let recovered = NodePose3D::from_matrix(pose.to_matrix()).expect("the pose keeps volume");
    assert!((recovered.position - pose.position).length() < 1e-5);
    assert!((recovered.scale - pose.scale).length() < 1e-5);
    assert!(recovered.rotation.dot(pose.rotation).abs() > 0.9999);
    let flat = NodePose3D::new(Vector3::ZERO, Quaternion::IDENTITY, Vector3::new(1.0, 0.0, 1.0));
    assert_eq!(NodePose3D::from_matrix(flat.to_matrix()), None);
}
