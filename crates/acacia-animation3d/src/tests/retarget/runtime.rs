use super::*;
use crate::pose::PoseBuffer;
use crate::root_motion::RootMotionDelta;

fn assert_pose_eq(actual: &PoseBuffer, expected: &[BoneTransform]) {
    assert_eq!(actual.transforms.len(), expected.len());
    for (actual, expected) in actual.transforms.iter().zip(expected) {
        assert!(actual.translation.abs_diff_eq(expected.translation, 1e-4));
        assert!(
            actual.rotation.dot(expected.rotation).abs() > 1.0 - 1e-4,
            "{actual:?} != {expected:?}"
        );
        assert!(actual.scale.abs_diff_eq(expected.scale, 1e-4));
    }
}

#[test]
fn rest_pose_maps_to_target_rest_across_alignment_and_limb_lengths() {
    let source = skeleton();
    let mut target = skeleton();
    target.rest_pose[0].rotation = Quat::from_rotation_y(0.4);
    target.rest_pose[0].scale = Vec3::splat(2.0);
    target.rest_pose[1].rotation = Quat::from_rotation_z(0.8);
    target.rest_pose[1].translation = Vec3::Y * 3.0;
    target.rest_pose[2].translation = Vec3::X * 2.0;
    let mut descriptor = descriptor();
    descriptor.rest_alignment = Quat::from_rotation_x(0.3);
    let map = descriptor.compile(&source, &target).unwrap();
    let mut output = PoseBuffer::new(0);
    map.bind(&source, &target)
        .unwrap()
        .apply(
            &PoseBuffer::from_rest_pose(&source),
            &mut output,
            &mut RetargetScratch::default(),
        )
        .unwrap();
    assert_pose_eq(&output, &target.rest_pose);
}

#[test]
fn rotation_keeps_target_limb_offsets_instead_of_rotating_about_source_pivots() {
    let source = skeleton();
    let mut target = skeleton();
    target.rest_pose[1].translation.y = 4.0;
    let map = descriptor().compile(&source, &target).unwrap();
    let mut pose = PoseBuffer::from_rest_pose(&source);
    pose.transforms[1].rotation = Quat::from_rotation_z(0.6);
    let mut output = PoseBuffer::new(0);
    map.bind(&source, &target)
        .unwrap()
        .apply(&pose, &mut output, &mut RetargetScratch::default())
        .unwrap();
    assert_eq!(output.transforms[1].translation, Vec3::Y * 4.0);
    assert!(
        output.transforms[1]
            .rotation
            .abs_diff_eq(pose.transforms[1].rotation, 1e-5)
    );
    assert_eq!(
        output.transforms[2].translation,
        target.rest_pose[2].translation
    );
    assert!(
        output.transforms[2]
            .rotation
            .abs_diff_eq(Quat::IDENTITY, 1e-5)
    );
}

#[test]
fn scaled_translation_and_relative_scale_are_opt_in() {
    let source = skeleton();
    let target = skeleton();
    let mut descriptor = descriptor();
    descriptor.translation_scale = 3.0;
    descriptor.mappings[1].translation = RetargetTranslation::ScaledDelta;
    descriptor.mappings[1].relative_scale = true;
    let map = descriptor.compile(&source, &target).unwrap();
    let mut pose = PoseBuffer::from_rest_pose(&source);
    pose.transforms[0].translation.x = 3.0;
    pose.transforms[1].translation.x = 2.0;
    pose.transforms[1].scale = Vec3::new(1.5, 2.0, 0.5);
    let mut output = PoseBuffer::new(0);
    map.bind(&source, &target)
        .unwrap()
        .apply(&pose, &mut output, &mut RetargetScratch::default())
        .unwrap();
    assert_eq!(output.transforms[0].translation, Vec3::ZERO);
    assert_eq!(output.transforms[1].translation, Vec3::new(6.0, 1.0, 0.0));
    assert_eq!(output.transforms[1].scale, pose.transforms[1].scale);
}

#[test]
fn omitted_bones_keep_their_local_rest_pose_and_follow_mapped_parents() {
    let source = skeleton();
    let target = skeleton();
    let mut descriptor = descriptor();
    descriptor.mappings.pop();
    descriptor.unmapped_bones = UnmappedBonePolicy::RestPose;
    let map = descriptor.compile(&source, &target).unwrap();
    let mut pose = PoseBuffer::from_rest_pose(&source);
    pose.transforms[1].rotation = Quat::from_rotation_z(0.6);
    let mut output = PoseBuffer::new(0);
    map.bind(&source, &target)
        .unwrap()
        .apply(&pose, &mut output, &mut RetargetScratch::default())
        .unwrap();
    assert_eq!(output.transforms[2], target.rest_pose[2]);
    let actual = output.transforms[1].to_mat4() * output.transforms[2].to_mat4();
    assert!(
        actual
            .transform_point3(Vec3::ZERO)
            .abs_diff_eq(Vec3::Y + pose.transforms[1].rotation * Vec3::X, 1e-5)
    );
}

#[test]
fn invalid_source_samples_do_not_partially_overwrite_the_target() {
    let source = skeleton();
    let target = skeleton();
    let map = descriptor().compile(&source, &target).unwrap();
    let binding = map.bind(&source, &target).unwrap();
    let mut pose = PoseBuffer::from_rest_pose(&source);
    pose.transforms[2].translation.x = f32::NAN;
    let mut output = PoseBuffer::from_rest_pose(&target);
    assert!(
        binding
            .apply(&pose, &mut output, &mut RetargetScratch::default())
            .is_err()
    );
    assert_pose_eq(&output, &target.rest_pose);
    pose.transforms.pop();
    assert!(
        binding
            .apply(&pose, &mut output, &mut RetargetScratch::default())
            .is_err()
    );
    assert_pose_eq(&output, &target.rest_pose);
}

fn compose(a: RootMotionDelta, b: RootMotionDelta) -> RootMotionDelta {
    RootMotionDelta {
        translation: a.translation + a.rotation * b.translation,
        rotation: (a.rotation * b.rotation).normalize(),
    }
}

#[test]
fn root_motion_transfer_preserves_composition_including_rotating_displacement() {
    let skeleton = skeleton();
    let mut descriptor = descriptor();
    descriptor.translation_scale = 2.5;
    descriptor.rest_alignment = Quat::from_rotation_y(0.8);
    descriptor.root_motion = Some(RetargetRootMotion {
        source: BonePath::new(["root"]),
        target: BonePath::new(["root"]),
    });
    let map = descriptor.compile(&skeleton, &skeleton).unwrap();
    let a = RootMotionDelta {
        translation: Vec3::new(1.0, 2.0, 3.0),
        rotation: Quat::from_rotation_z(0.6),
    };
    let b = RootMotionDelta {
        translation: Vec3::new(-2.0, 3.0, 0.5),
        rotation: Quat::from_rotation_x(-0.3),
    };
    let together = map.transfer_root_motion(compose(a, b)).unwrap();
    let separately = compose(
        map.transfer_root_motion(a).unwrap(),
        map.transfer_root_motion(b).unwrap(),
    );
    assert!(
        together
            .translation
            .abs_diff_eq(separately.translation, 1e-4)
    );
    assert!(together.rotation.dot(separately.rotation).abs() > 1.0 - 1e-5);
    descriptor.root_motion = None;
    let discarded = descriptor
        .compile(&skeleton, &skeleton)
        .unwrap()
        .transfer_root_motion(a)
        .unwrap();
    assert_eq!(discarded.translation, Vec3::ZERO);
    assert_eq!(discarded.rotation, Quat::IDENTITY);
}
