use super::*;

#[test]
fn test_root_motion_delta_default() {
    let delta = RootMotionDelta::default();
    assert_eq!(delta.translation, Vec3::ZERO);
    assert_eq!(delta.rotation, Quat::IDENTITY);
}
