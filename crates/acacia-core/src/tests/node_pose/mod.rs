use super::*;

#[test]
fn node_pose_2d_identity_and_affine_round_trip() {
    assert_eq!(NodePose2D::default(), NodePose2D::IDENTITY);
    let pose = NodePose2D::new(Vec2::new(3.0, -4.0), core::f32::consts::FRAC_PI_2, Vec2::new(2.0, 3.0));
    let affine = pose.to_affine();
    let transformed = affine.transform_point2(Vec2::X);
    assert!((transformed - Vec2::new(3.0, -2.0)).length() < 1e-5);
}

#[test]
fn node_pose_3d_identity_and_mat4_round_trip() {
    assert_eq!(NodePose3D::default(), NodePose3D::IDENTITY);
    let pose = NodePose3D::new(
        Vec3::new(1.0, 2.0, 3.0),
        Quat::from_rotation_y(core::f32::consts::FRAC_PI_2),
        Vec3::new(2.0, 3.0, 4.0),
    );
    let recovered = NodePose3D::from_mat4(pose.to_mat4());
    assert!((recovered.position - pose.position).length() < 1e-5);
    assert!((recovered.scale - pose.scale).length() < 1e-5);
    assert!(recovered.rotation.dot(pose.rotation).abs() > 0.9999);
}
