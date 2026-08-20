use super::*;
use crate::pose::PoseBuffer;
use crate::skeleton::Skeleton;

/// Build a simple 3-bone chain along the Y axis:
/// bone 0 at origin, bone 1 at (0,1,0), bone 2 at (0,2,0).
fn make_chain_skeleton() -> (Skeleton, PoseBuffer) {
    let rest = vec![
        BoneTransform {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
        BoneTransform {
            translation: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
        BoneTransform {
            translation: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    ];
    let skel = Skeleton::new(
        vec!["Root".into(), "Mid".into(), "Tip".into()],
        vec![-1, 0, 1],
        rest.clone(),
        vec![Mat4::IDENTITY; 3],
    );
    let pose = PoseBuffer { transforms: rest };
    (skel, pose)
}

#[test]
fn test_two_bone_ik_at_rest() {
    let (skel, mut pose) = make_chain_skeleton();
    let orig = pose.transforms.clone();

    // Target is already at the tip position (0, 2, 0).
    solve_two_bone_ik(
        &skel,
        &mut pose,
        0,
        1,
        2,
        Vec3::new(0.0, 2.0, 0.0),
        Vec3::new(0.0, 1.0, 1.0),
        1.0,
    );

    // Rotations should be (approximately) unchanged.
    for (i, orig_t) in orig.iter().enumerate().take(2) {
        let dot = pose.transforms[i].rotation.dot(orig_t.rotation).abs();
        assert!(
            dot > 0.99,
            "bone {i} rotation changed unexpectedly: dot = {dot}"
        );
    }
}

#[test]
fn test_two_bone_ik_reach_clamp() {
    let (skel, mut pose) = make_chain_skeleton();

    // Target far beyond max reach (upper=1, lower=1, max=2).
    solve_two_bone_ik(
        &skel,
        &mut pose,
        0,
        1,
        2,
        Vec3::new(0.0, 100.0, 0.0),
        Vec3::new(0.0, 1.0, 1.0),
        1.0,
    );

    // After solving, tip should be near max reach distance from root.
    let model = compute_model_transforms(&skel, &pose);
    let root_pos = position_from_mat4(&model[0]);
    let tip_pos = position_from_mat4(&model[2]);
    let dist = (tip_pos - root_pos).length();

    assert!(dist > 1.8, "tip should be near max reach (2.0), got {dist}");
}

#[test]
fn test_ccd_converges() {
    let (skel, mut pose) = make_chain_skeleton();
    let target = Vec3::new(1.0, 1.0, 0.0);

    solve_ccd_ik(&skel, &mut pose, &[0, 1, 2], target, 20, 0.01, 1.0);

    let model = compute_model_transforms(&skel, &pose);
    let tip_pos = position_from_mat4(&model[2]);
    let error = (tip_pos - target).length();

    assert!(
        error < 0.1,
        "CCD should converge near target, got error = {error}"
    );
}

#[test]
fn test_fabrik_converges() {
    let (skel, mut pose) = make_chain_skeleton();
    let target = Vec3::new(1.0, 1.0, 0.0);

    solve_fabrik(&skel, &mut pose, &[0, 1, 2], target, 20, 0.01, 1.0);

    let model = compute_model_transforms(&skel, &pose);
    let tip_pos = position_from_mat4(&model[2]);
    let error = (tip_pos - target).length();

    assert!(
        error < 0.1,
        "FABRIK should converge near target, got error = {error}"
    );
}
