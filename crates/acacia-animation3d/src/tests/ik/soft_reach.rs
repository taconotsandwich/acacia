use super::*;

#[test]
fn soft_reach_is_opt_in_and_leaves_the_near_region_exact() {
    let (skeleton, pose) = make_chain_skeleton(3);
    for target in [Vec3::ZERO, Vec3::Y, Vec3::new(3.0, 4.0, 0.0)] {
        assert_eq!(
            soften_chain_target(&skeleton, &pose, &[0, 1, 2], target, 0.0),
            target
        );
    }
    for distance in [0.0, 0.5, 1.0, 1.5] {
        let target = Vec3::X * distance;
        assert_eq!(
            soften_chain_target(&skeleton, &pose, &[0, 1, 2], target, 0.25),
            target
        );
    }
}

#[test]
fn soft_reach_is_continuous_at_the_zone_and_full_extension() {
    let (skeleton, pose) = make_chain_skeleton(3);
    let soften =
        |distance| soften_chain_target(&skeleton, &pose, &[0, 1, 2], Vec3::X * distance, 0.25).x;
    let step = 0.001;
    for boundary in [1.5, 2.0] {
        let before = soften(boundary - step);
        let center = soften(boundary);
        let after = soften(boundary + step);
        assert!(before < center && center < after && after < 2.0);
        assert!(((center - before) - (after - center)).abs() < 1e-5);
    }
    assert!(((soften(1.501) - soften(1.5)) / step - 1.0).abs() < 0.002);
    assert!((soften(2.0) - (2.0 - 0.5 / std::f32::consts::E)).abs() < 1e-6);
}

#[test]
fn soft_reach_scales_and_rotates_with_the_rig() {
    let (skeleton, mut pose) = make_chain_skeleton(3);
    let rotation = Quat::from_rotation_z(0.7);
    let origin = Vec3::new(3.0, -1.0, 2.0);
    let target = Vec3::new(1.0, 2.0, 0.5);
    let original = soften_chain_target(&skeleton, &pose, &[0, 1, 2], target, 0.25);
    pose.transforms[0].translation = origin;
    pose.transforms[0].rotation = rotation;
    pose.transforms[0].scale = Vec3::splat(3.0);
    let result = soften_chain_target(
        &skeleton,
        &pose,
        &[0, 1, 2],
        origin + rotation * target * 3.0,
        0.25,
    );
    assert!(result.abs_diff_eq(origin + rotation * original * 3.0, 1e-5));
}
