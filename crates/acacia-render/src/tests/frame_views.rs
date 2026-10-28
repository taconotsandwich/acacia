use super::*;

#[test]
fn jitter_support_expands_the_same_unprojected_frustum() {
    let exact = frustum_corners_world(Mat4::IDENTITY, 0.0, 1.0, Vec2::ZERO);
    let padded = frustum_corners_world(Mat4::IDENTITY, 0.0, 1.0, Vec2::new(0.1, 0.2));
    assert_eq!(exact[0], Vec3::new(-1.0, -1.0, 0.0));
    assert_eq!(padded[0], Vec3::new(-1.1, -1.2, 0.0));
    assert_eq!(padded[7], Vec3::new(1.1, 1.2, 1.0));
}
