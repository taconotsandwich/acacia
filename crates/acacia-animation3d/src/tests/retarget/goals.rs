use super::chains::{chain_descriptor, joint, keys, model_rotations, retarget, same_rotation};
use super::*;
use crate::clip::{AnimationClip3D, BoneTrack};
use crate::clip_source::LoadedClipSource;
use crate::curve::{AnimationCurve, InterpolationMode};
use crate::pose::PoseBuffer;
use crate::retarget::RetargetGoalSpace::{ChainRoot, Model};
use crate::skeleton::SkeletonLod;
use std::sync::Arc;

/// `root`, `tail` below it, then joints `c0..` with `c0` at `hip` and each
/// next one `segments` further up +Y. Joint `c{k}` is bone `k + 2`, so a LOD
/// that culls the tail shifts every joint's index.
fn limb(hip: Vec3, segments: &[f32]) -> Skeleton {
    let count = segments.len() + 3;
    let names = ["root".to_string(), "tail".to_string()]
        .into_iter()
        .chain((0..count - 2).map(|joint| format!("c{joint}")))
        .collect();
    let parents = [-1, 0, 0].into_iter().chain(2..count as i16 - 1).collect();
    let rest = [Vec3::ZERO, -Vec3::Y, hip]
        .into_iter()
        .chain(segments.iter().map(|&length| Vec3::Y * length))
        .map(|translation| BoneTransform {
            translation,
            ..BoneTransform::IDENTITY
        })
        .collect();
    Skeleton::new(names, parents, rest, vec![Mat4::IDENTITY; count])
}

/// The three source joints onto target joints `c0..=c{tip}`.
fn leg(tip: usize, goal: Option<RetargetGoal>) -> RetargetMapDescriptor {
    let mut descriptor = chain_descriptor(3, tip + 1);
    descriptor.chains[0].goal = goal;
    descriptor
}

fn goal(space: RetargetGoalSpace, weight: f32) -> Option<RetargetGoal> {
    Some(RetargetGoal { space, weight })
}

/// The rest pose with joint `c{k}` turned by `angle` about +Z for each pair.
fn bent(skeleton: &Skeleton, bends: &[(usize, f32)]) -> PoseBuffer {
    let mut pose = PoseBuffer::from_rest_pose(skeleton);
    for &(joint, angle) in bends {
        pose.transforms[joint + 2].rotation = Quat::from_rotation_z(angle);
    }
    pose
}

/// Compiles `descriptor` and retargets `pose` with it into a valid pose.
fn retarget_with(
    descriptor: &RetargetMapDescriptor,
    source: &Skeleton,
    target: &Skeleton,
    pose: &PoseBuffer,
) -> PoseBuffer {
    let map = descriptor.compile(source, target).unwrap();
    let output = retarget(&map, source, target, pose);
    assert!(output.transforms.iter().all(|bone| {
        bone.translation.is_finite() && bone.scale.is_finite() && bone.rotation.is_normalized()
    }));
    output
}

fn positions(skeleton: &Skeleton, pose: &PoseBuffer) -> Vec<Vec3> {
    let mut models: Vec<Mat4> = Vec::with_capacity(pose.transforms.len());
    for (transform, &parent) in pose.transforms.iter().zip(&skeleton.parent_indices) {
        let parent = usize::try_from(parent).map_or(Mat4::IDENTITY, |parent| models[parent]);
        models.push(parent * transform.to_mat4());
    }
    models.iter().map(|model| model.w_axis.truncate()).collect()
}

/// The unit direction joint `c1` bends off the axis from `c0` to `c2`.
fn bend(positions: &[Vec3]) -> Vec3 {
    let axis = (positions[4] - positions[2]).normalize();
    let offset = positions[3] - positions[2];
    (offset - axis * offset.dot(axis)).normalize()
}

/// Every component's bits, so that `-0.0` differs from `0.0`.
fn bits(pose: &PoseBuffer) -> Vec<u32> {
    pose.transforms
        .iter()
        .flat_map(|bone| {
            bone.translation
                .to_array()
                .into_iter()
                .chain(bone.rotation.to_array())
                .chain(bone.scale.to_array())
        })
        .map(f32::to_bits)
        .collect()
}

/// Samples a clip that bends every source bone through `map` at three times,
/// in full and on the target LOD that requires bone `required`.
fn sampled(
    map: &RetargetMap,
    source: &Skeleton,
    target: &Skeleton,
    required: u16,
) -> Vec<(PoseBuffer, PoseBuffer)> {
    let mut clip = AnimationClip3D::new(map.source_skeleton(), 1.0, 30.0);
    for bone in 0..source.bone_count {
        let translation = source.rest_pose[bone as usize].translation;
        let bend = if bone % 2 == 0 { 0.6 } else { -1.2 };
        clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
            bone_index: bone,
            translations: AnimationCurve::new(
                keys(translation, translation),
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(
                keys(
                    Quat::IDENTITY,
                    Quat::from_rotation_z(bend) * Quat::from_rotation_x(0.1),
                ),
                InterpolationMode::Linear,
            ),
            scales: AnimationCurve::new(keys(Vec3::ONE, Vec3::ONE), InterpolationMode::Linear),
        });
    }
    let loaded = LoadedClipSource::from_assets(
        Arc::new(clip),
        map.target_skeleton(),
        Some((Arc::new(map.clone()), Arc::new(source.clone()))),
    )
    .unwrap();
    let target = Arc::new(target.clone());
    let lod = Arc::new(SkeletonLod::compile(&target, [required]).unwrap());
    let mut full_scratch = Default::default();
    let mut lod_scratch = Default::default();
    [0.3, 0.75, 1.0]
        .into_iter()
        .map(|time| {
            let mut full = PoseBuffer::new(0);
            let mut compact = PoseBuffer::new(0);
            loaded
                .sample(&target, time, &mut full, &mut full_scratch)
                .unwrap();
            loaded
                .sample_lod(&lod, time, &mut compact, &mut lod_scratch)
                .unwrap();
            (full, compact)
        })
        .collect()
}

#[test]
fn goals_bring_the_chain_tip_where_copied_rotations_miss() {
    let source = limb(Vec3::Y, &[1.0, 1.0]);
    let pose = bent(&source, &[(0, 0.4), (1, -1.2)]);
    let source_positions = positions(&source, &pose);
    let (source_root, source_tip) = (source_positions[2], source_positions[4]);
    let scaled = |tip, goal| RetargetMapDescriptor {
        translation_scale: 2.0,
        ..leg(tip, goal)
    };
    let solved = |descriptor: RetargetMapDescriptor, target: &Skeleton| {
        positions(target, &retarget_with(&descriptor, &source, target, &pose))
    };

    // Twice the source's size, in other proportions.
    let target = limb(Vec3::Y * 2.0, &[1.2, 2.8]);
    let rotated = solved(scaled(2, None), &target)[4];
    assert!(rotated.distance(source_tip * 2.0) > 0.1, "{rotated}");
    let reached = solved(scaled(2, goal(Model, 1.0)), &target)[4];
    assert!(reached.distance(source_tip * 2.0) < 1e-4, "{reached}");

    // A chain-root goal scales by the chains' rest length ratio, 3/2 here.
    let target = limb(Vec3::Y * 1.5, &[0.9, 2.1]);
    let reached = solved(scaled(2, goal(ChainRoot, 1.0)), &target);
    let expected = reached[2] + (source_tip - source_root) * 1.5;
    assert!(reached[4].distance(expected) < 1e-4, "{}", reached[4]);

    // Five bones solve through FABRIK, to 1e-4 of their rest length of 4.
    let target = limb(Vec3::Y * 2.0, &[0.6, 1.0, 1.4, 1.0]);
    let reached = solved(scaled(4, goal(Model, 1.0)), &target)[6];
    assert!(reached.distance(source_tip * 2.0) <= 4e-4, "{reached}");

    // A target model space turned by the rest alignment turns the goal too.
    let alignment = Quat::from_rotation_z(0.5);
    let mut target = limb(Vec3::Y, &[0.6, 1.4]);
    target.rest_pose[0].rotation = alignment;
    let aligned = RetargetMapDescriptor {
        rest_alignment: alignment,
        ..leg(2, goal(Model, 1.0))
    };
    let reached = solved(aligned, &target)[4];
    assert!(reached.distance(alignment * source_tip) < 1e-4, "{reached}");
}

#[test]
fn chain_goals_preserve_relative_precision_across_rig_scales() {
    let source = limb(Vec3::Y, &[1.0, 1.0]);
    let pose = bent(&source, &[(0, 0.4), (1, -1.2)]);
    let expected = positions(&source, &pose)[4] * 2.0;
    for scale in [0.01, 1.0, 100.0] {
        let lengths = [0.6, 1.0, 1.4, 1.0].map(|length| length * scale);
        let target = limb(Vec3::Y * (2.0 * scale), &lengths);
        let descriptor = RetargetMapDescriptor {
            translation_scale: 2.0 * scale,
            ..leg(4, goal(Model, 1.0))
        };
        let reached = positions(
            &target,
            &retarget_with(&descriptor, &source, &target, &pose),
        )[6] / scale;
        assert!(
            reached.distance(expected) <= 4e-4,
            "scale {scale}: {reached} did not reach {expected}"
        );
    }
}

#[test]
fn a_goal_of_weight_zero_leaves_the_rotation_pass_bit_for_bit() {
    let source = limb(Vec3::Y, &[1.0, 1.0]);
    let target = limb(Vec3::Y, &[0.6, 1.4]);
    let without = leg(2, None).compile(&source, &target).unwrap();
    let idle = leg(2, goal(Model, 0.0)).compile(&source, &target).unwrap();
    assert!(without.goals.is_empty());
    assert_eq!(idle.goals.len(), 1);
    let pose = bent(&source, &[(0, 0.4), (1, -1.2)]);
    assert_eq!(
        bits(&retarget(&idle, &source, &target, &pose)),
        bits(&retarget(&without, &source, &target, &pose))
    );
    // The LOD keeps the whole chain, so its projection keeps the goal.
    for ((full, compact), (idle_full, idle_compact)) in sampled(&without, &source, &target, 4)
        .iter()
        .zip(&sampled(&idle, &source, &target, 4))
    {
        assert_eq!(bits(idle_full), bits(full));
        assert_eq!(bits(idle_compact), bits(compact));
    }
}

#[test]
fn half_weight_moves_the_tip_part_of_the_way_to_its_goal() {
    let source = limb(Vec3::Y, &[1.0, 1.0]);
    let target = limb(Vec3::Y, &[0.6, 1.4]);
    let pose = bent(&source, &[(0, 0.4), (1, -1.2)]);
    let source_tip = positions(&source, &pose)[4];
    let miss = |goal| {
        let output = retarget_with(&leg(2, goal), &source, &target, &pose);
        positions(&target, &output)[4].distance(source_tip)
    };
    let (rotated, half) = (miss(None), miss(goal(Model, 0.5)));
    assert!(half > 1e-3 && half < rotated - 1e-3, "{half} of {rotated}");
}

#[test]
fn the_tip_keeps_its_retargeted_rotation_and_the_mid_joint_its_bend_side() {
    let source = limb(Vec3::Y, &[1.0, 1.0]);
    let mut pose = bent(&source, &[(0, 0.5), (1, -1.0)]);
    pose.transforms[4].rotation = Quat::from_rotation_x(0.4) * Quat::from_rotation_z(0.3);
    let source_tip = positions(&source, &pose)[4];
    // With the hip moved aside, the goal lies across the thigh's line from
    // the tip, where a pole at the knee itself would flip the knee.
    let target = limb(Vec3::new(1.2, 1.0, 0.0), &[1.2, 1.2]);
    let rotated = retarget_with(&leg(2, None), &source, &target, &pose);
    let solved = retarget_with(&leg(2, goal(Model, 1.0)), &source, &target, &pose);
    let solved_positions = positions(&target, &solved);
    assert!(solved_positions[4].distance(source_tip) < 1e-4);
    assert!(same_rotation(
        model_rotations(&target, &solved)[4],
        model_rotations(&target, &rotated)[4],
        1e-5
    ));
    assert!(bend(&solved_positions).dot(bend(&positions(&target, &rotated))) > 0.5);
}

#[test]
fn a_scaled_chain_keeps_its_translations_and_scales_and_still_reaches() {
    let source = limb(Vec3::Y, &[1.0, 1.0]);
    let pose = bent(&source, &[(0, 0.4), (1, -1.2)]);
    let goal_position = positions(&source, &pose)[4];
    // Segments of 0.6 and 2.1 in model space, below a root of scale 2.
    let mut target = limb(Vec3::Y * 0.5, &[0.3, 0.7]);
    target.rest_pose[0].scale = Vec3::splat(2.0);
    target.rest_pose[3].scale = Vec3::splat(1.5);
    let rotated = retarget_with(&leg(2, None), &source, &target, &pose);
    let solved = retarget_with(&leg(2, goal(Model, 1.0)), &source, &target, &pose);
    for (solved, rotated) in solved.transforms.iter().zip(&rotated.transforms) {
        assert_eq!(solved.translation, rotated.translation);
        assert_eq!(solved.scale, rotated.scale);
    }
    let reached = positions(&target, &solved)[4];
    assert!(reached.distance(goal_position) < 1e-4, "{reached}");
}

#[test]
fn a_near_zero_segment_keeps_the_rotation_pass_instead_of_tripping_the_solver() {
    let source = limb(Vec3::Y, &[1.0, 1.0]);
    let pose = bent(&source, &[(0, 0.4), (1, -1.2)]);
    // A knee 5e-6 from the hip lies inside the two-bone solver's reach margin.
    let target = limb(Vec3::Y, &[5e-6, 1.5]);
    assert_eq!(
        retarget_with(&leg(2, goal(Model, 1.0)), &source, &target, &pose).transforms,
        retarget_with(&leg(2, None), &source, &target, &pose).transforms
    );
}

#[test]
fn an_unreachable_goal_straightens_the_chain_toward_it() {
    let source = limb(Vec3::Y, &[1.0, 1.0]);
    let pose = bent(&source, &[(0, 0.8), (1, -0.4)]);
    let goal_position = positions(&source, &pose)[4];
    // Both chains are 1.2 long, and the goal lies 1.96 from their root.
    for segments in [&[0.5, 0.7][..], &[0.2, 0.3, 0.4, 0.3]] {
        let target = limb(Vec3::Y, segments);
        let descriptor = leg(segments.len(), goal(Model, 1.0));
        let joints = positions(
            &target,
            &retarget_with(&descriptor, &source, &target, &pose),
        );
        let direction = (goal_position - joints[2]).normalize();
        let mut reach = 0.0;
        for (joint, length) in joints[3..].iter().zip(segments) {
            reach += length;
            let straight = joints[2] + direction * reach;
            assert!(joint.distance(straight) < 5e-3, "{joint} {straight}");
        }
    }
}

#[test]
fn a_straight_chain_bends_like_its_rest_pose_or_stays_as_retargeted() {
    // Straight at rest too, nothing picks a bend plane: the goal leaves the
    // rotation pass alone, though it lies off the chain and needs a bend.
    let source = limb(Vec3::Y, &[0.5, 0.5]);
    let target = limb(Vec3::new(0.3, 1.0, 0.0), &[0.6, 1.4]);
    let pose = PoseBuffer::from_rest_pose(&source);
    assert_eq!(
        retarget_with(&leg(2, goal(Model, 1.0)), &source, &target, &pose).transforms,
        retarget_with(&leg(2, None), &source, &target, &pose).transforms
    );

    // A knee bent at rest that the source straightens, with the chain swung
    // around: the goal bends it toward the rest bend in the swung frame.
    let mut target = limb(Vec3::Y, &[1.0, 1.0]);
    target.rest_pose[3].rotation = Quat::from_rotation_z(-0.4);
    let pose = bent(&source, &[(0, 2.5), (1, 0.4)]);
    let goal_position = positions(&source, &pose)[4];
    let rotated = retarget_with(&leg(2, None), &source, &target, &pose);
    let straight = positions(&target, &rotated);
    assert!(
        (straight[3] - straight[2])
            .cross(straight[4] - straight[2])
            .length()
            < 1e-5
    );
    let solved = retarget_with(&leg(2, goal(Model, 1.0)), &source, &target, &pose);
    let solved = positions(&target, &solved);
    assert!(solved[4].distance(goal_position) < 1e-4, "{}", solved[4]);
    let rest_bend = bend(&positions(&target, &PoseBuffer::from_rest_pose(&target)));
    let carried = model_rotations(&target, &rotated)[2] * rest_bend;
    assert!(bend(&solved).dot(carried) > 0.5);
}

#[test]
fn a_child_chain_solves_after_its_parent_chain_goal_moved_it() {
    // A spine c0..c2 carrying an arm c3..c5, in other proportions.
    let source = limb(Vec3::Y, &[1.0, 1.0, 0.5, 1.0, 1.0]);
    let target = limb(Vec3::Y, &[0.6, 1.4, 0.5, 0.6, 1.4]);
    let mut descriptor = leg(2, goal(Model, 1.0));
    let arm = RetargetChain {
        root: joint(3),
        tip: joint(5),
    };
    let arm = RetargetChainMapping {
        source: arm.clone(),
        target: arm,
        ..descriptor.chains[0].clone()
    };
    // Listed first, the arm still solves after the spine.
    descriptor.chains.insert(0, arm);
    let pose = bent(&source, &[(0, 0.3), (1, -0.6), (3, 0.5), (4, -1.0)]);
    let goals = positions(&source, &pose);
    let reached = positions(
        &target,
        &retarget_with(&descriptor, &source, &target, &pose),
    );
    for tip in [4, 7] {
        assert!(
            reached[tip].distance(goals[tip]) < 1e-4,
            "{tip}: {}",
            reached[tip]
        );
    }
}

#[test]
fn goals_need_three_target_bones_a_unit_weight_and_a_source_length() {
    let source = limb(Vec3::Y, &[1.0, 1.0]);
    let target = limb(Vec3::Y, &[0.6, 1.4]);
    assert!(matches!(
        leg(1, goal(Model, 1.0)).compile(&source, &limb(Vec3::Y, &[2.0])),
        Err(RetargetError::InvalidGoal { reason, .. }) if reason.contains("three bones")
    ));
    for weight in [-0.1, 1.1, f32::NAN, f32::INFINITY] {
        assert!(matches!(
            leg(2, goal(Model, weight)).compile(&source, &target),
            Err(RetargetError::InvalidSetting {
                field: "goal.weight",
                ..
            })
        ));
    }
    let point = limb(Vec3::Y, &[0.0, 0.0]);
    assert!(leg(2, goal(Model, 1.0)).compile(&point, &target).is_ok());
    assert!(matches!(
        leg(2, goal(ChainRoot, 1.0)).compile(&point, &target),
        Err(RetargetError::InvalidGoal { reason, .. }) if reason.contains("rest length")
    ));

    // Optional chains missing their target or source drop their goals.
    let mut optional = leg(2, goal(Model, 1.0));
    optional.chains[0].optional = true;
    optional.unmapped_bones = UnmappedBonePolicy::RestPose;
    let mut skipped = optional.clone();
    skipped.chains[0].target.tip = BonePath::new(["root", "c0", "absent"]);
    assert!(skipped.compile(&source, &target).unwrap().goals.is_empty());
    let mut unmapped = optional;
    unmapped.chains[0].source.tip = BonePath::new(["root", "c0", "absent"]);
    assert!(unmapped.compile(&source, &target).unwrap().goals.is_empty());
}

#[test]
fn tampered_goals_fail_validation() {
    let source = limb(Vec3::Y, &[1.0, 1.0]);
    let target = limb(Vec3::Y, &[0.6, 1.4]);
    let valid = leg(2, goal(ChainRoot, 1.0))
        .compile(&source, &target)
        .unwrap();
    let tampering: [fn(&mut ChainGoal); 6] = [
        |goal| {
            goal.chain.pop();
        },
        |goal| goal.chain[2] = 9,
        |goal| goal.chain.swap(1, 2),
        |goal| goal.source_tip = 9,
        |goal| goal.weight = f32::NAN,
        |goal| goal.scale = f32::INFINITY,
    ];
    for tamper in tampering {
        let mut map = valid.clone();
        tamper(&mut map.goals[0]);
        assert!(matches!(map.validate(), Err(RetargetError::InvalidMap(_))));
    }
    // In order and in range, but the tail is not the parent of `c0`.
    let mut map = valid;
    map.goals[0].chain = vec![1, 2, 3];
    map.validate().unwrap();
    assert!(matches!(
        map.validate_skeletons(&source, &target),
        Err(RetargetError::InvalidMap(_))
    ));
}

#[test]
fn lod_keeps_a_goal_only_with_its_chain_tip() {
    let source = limb(Vec3::Y, &[1.0, 1.0]);
    let target = limb(Vec3::Y, &[0.6, 1.4]);
    let with_goal = leg(2, goal(Model, 1.0)).compile(&source, &target).unwrap();
    let without = leg(2, None).compile(&source, &target).unwrap();
    // Both LODs cull the tails, which shifts every kept index down by one.
    let projected = |required| {
        let lod = SkeletonLod::compile(&target, [required]).unwrap();
        with_goal.project_lod(&source, &lod).unwrap().1.goals
    };
    let kept = projected(4);
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].chain, [1, 2, 3]);
    assert_eq!([kept[0].source_root, kept[0].source_tip], [1, 3]);
    assert!(projected(3).is_empty());

    // The goal turns the full chain at every sampled time.
    for ((solved, _), (rotated, _)) in sampled(&with_goal, &source, &target, 4)
        .iter()
        .zip(&sampled(&without, &source, &target, 4))
    {
        let (solved, rotated) = (
            solved.transforms[2].rotation,
            rotated.transforms[2].rotation,
        );
        assert!(!same_rotation(solved, rotated, 1e-3));
    }
    // With the tip, the LOD solves like the full pose; without it, the goal
    // is dropped and the chain keeps the rotation pass.
    for (required, reference) in [(4, &with_goal), (3, &without)] {
        let lod = SkeletonLod::compile(&target, [required]).unwrap();
        for ((full, _), (_, compact)) in sampled(reference, &source, &target, required)
            .iter()
            .zip(&sampled(&with_goal, &source, &target, required))
        {
            assert_eq!(compact.transforms.len(), lod.bones().len());
            for (&bone, pose) in lod.bones().iter().zip(&compact.transforms) {
                let expected = full.transforms[bone as usize];
                assert!(pose.translation.abs_diff_eq(expected.translation, 1e-6));
                assert!(pose.rotation.abs_diff_eq(expected.rotation, 1e-6), "{bone}");
                assert!(pose.scale.abs_diff_eq(expected.scale, 1e-6));
            }
        }
    }
}
