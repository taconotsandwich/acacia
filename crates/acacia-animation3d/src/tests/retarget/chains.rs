use super::*;
use crate::clip::{AnimationClip3D, BoneTrack};
use crate::clip_source::LoadedClipSource;
use crate::curve::{AnimationCurve, InterpolationMode, Keyframe};
use crate::pose::PoseBuffer;
use crate::root_motion::RootMotionDelta;
use crate::skeleton::SkeletonLod;
use std::sync::Arc;

/// `root`, then joints `c0..` up +Y whose consecutive distances are
/// `segments`, then `tail` below the root.
fn chain_skeleton(segments: &[f32]) -> Skeleton {
    let mut names = vec!["root".to_string()];
    let mut parents = vec![-1];
    let mut rest = vec![BoneTransform::IDENTITY];
    for (joint, length) in std::iter::once(1.0)
        .chain(segments.iter().copied())
        .enumerate()
    {
        names.push(format!("c{joint}"));
        parents.push(joint as i16);
        rest.push(BoneTransform {
            translation: Vec3::Y * length,
            ..BoneTransform::IDENTITY
        });
    }
    names.push("tail".into());
    parents.push(0);
    rest.push(BoneTransform {
        translation: -Vec3::Y,
        ..BoneTransform::IDENTITY
    });
    let count = names.len();
    Skeleton::new(names, parents, rest, vec![Mat4::IDENTITY; count])
}

/// The path of chain joint `c{index}`.
pub(super) fn joint(index: usize) -> BonePath {
    BonePath::new(
        std::iter::once("root".to_string()).chain((0..=index).map(|joint| format!("c{joint}"))),
    )
}

fn chain(joints: usize) -> RetargetChain {
    RetargetChain {
        root: joint(0),
        tip: joint(joints - 1),
    }
}

fn bone_mapping(path: BonePath) -> RetargetBoneMapping {
    RetargetBoneMapping {
        source: path.clone(),
        target: path,
        optional: false,
        translation: RetargetTranslation::RestPose,
        relative_scale: false,
    }
}

/// Maps the root and the tail bone to bone and the source chain onto the
/// target chain.
pub(super) fn chain_descriptor(
    source_joints: usize,
    target_joints: usize,
) -> RetargetMapDescriptor {
    RetargetMapDescriptor {
        mappings: vec![
            bone_mapping(BonePath::new(["root"])),
            bone_mapping(BonePath::new(["root", "tail"])),
        ],
        chains: vec![RetargetChainMapping {
            source: chain(source_joints),
            target: chain(target_joints),
            optional: false,
            translation: RetargetTranslation::RestPose,
            relative_scale: false,
            goal: None,
        }],
        ..descriptor()
    }
}

pub(super) fn retarget(
    map: &RetargetMap,
    source: &Skeleton,
    target: &Skeleton,
    pose: &PoseBuffer,
) -> PoseBuffer {
    let mut output = PoseBuffer::new(0);
    map.bind(source, target)
        .unwrap()
        .apply(pose, &mut output, &mut RetargetScratch::default())
        .unwrap();
    output
}

pub(super) fn model_rotations(skeleton: &Skeleton, pose: &PoseBuffer) -> Vec<Quat> {
    let mut rotations: Vec<Quat> = Vec::with_capacity(pose.transforms.len());
    for (transform, &parent) in pose.transforms.iter().zip(&skeleton.parent_indices) {
        let parent = usize::try_from(parent).map_or(Quat::IDENTITY, |parent| rotations[parent]);
        rotations.push(parent * transform.rotation);
    }
    rotations
}

/// Each bone's model-space rotation relative to its rest.
fn model_deltas(skeleton: &Skeleton, pose: &PoseBuffer) -> Vec<Quat> {
    let rest = model_rotations(skeleton, &PoseBuffer::from_rest_pose(skeleton));
    model_rotations(skeleton, pose)
        .into_iter()
        .zip(rest)
        .map(|(model, rest)| model * rest.conjugate())
        .collect()
}

/// `q` and `-q` are the same rotation.
pub(super) fn same_rotation(actual: Quat, expected: Quat, tolerance: f32) -> bool {
    actual.abs_diff_eq(expected, tolerance) || actual.abs_diff_eq(-expected, tolerance)
}

pub(super) fn keys<T: Serialize>(start: T, end: T) -> Vec<Keyframe<T>> {
    vec![
        Keyframe {
            time: 0.0,
            value: start,
        },
        Keyframe {
            time: 1.0,
            value: end,
        },
    ]
}

#[test]
fn chains_compile_root_to_tip_and_validate_their_ends() {
    let source = chain_skeleton(&[1.0, 1.0]);
    let target = chain_skeleton(&[0.5; 4]);
    let descriptor = chain_descriptor(3, 5);
    let compiled = |descriptor: &RetargetMapDescriptor| {
        let map = descriptor.compile(&source, &target).unwrap();
        map.bones
            .iter()
            .map(|bone| {
                let blend = bone
                    .blend
                    .as_ref()
                    .map(|blend| (blend.source, blend.weight));
                (bone.target, bone.source, blend)
            })
            .collect::<Vec<_>>()
    };
    // Target joints at 0, 1/4, 1/2, 3/4 and 1 of their chain sample the source
    // joints at 0, 1/2 and 1 of theirs.
    assert_eq!(
        compiled(&descriptor),
        [
            (0, 0, None),
            (1, 1, None),
            (2, 1, Some((2, 0.5))),
            (3, 2, None),
            (4, 2, Some((3, 0.5))),
            (5, 3, None),
            (6, 4, None),
        ]
    );
    // A one-bone source chain drives every target chain bone alone.
    let mut single = descriptor.clone();
    single.chains[0].source.tip = joint(0);
    assert!(
        compiled(&single)[1..6]
            .iter()
            .all(|&(_, source, blend)| source == 1 && blend.is_none())
    );

    let mut outside = descriptor.clone();
    outside.chains[0].target.root = BonePath::new(["root", "tail"]);
    assert!(matches!(
        outside.compile(&source, &target),
        Err(RetargetError::ChainTipOutsideRoot {
            side: SkeletonSide::Target,
            ..
        })
    ));
    let mut reversed = descriptor.clone();
    reversed.chains[0].source = RetargetChain {
        root: joint(2),
        tip: joint(0),
    };
    assert!(matches!(
        reversed.compile(&source, &target),
        Err(RetargetError::ChainTipOutsideRoot {
            side: SkeletonSide::Source,
            ..
        })
    ));
    let mut duplicate = descriptor.clone();
    duplicate.mappings.push(bone_mapping(joint(2)));
    assert!(matches!(
        duplicate.compile(&source, &target),
        Err(RetargetError::DuplicateTarget { bone: 3 })
    ));

    let mut missing = descriptor.clone();
    missing.chains[0].source.tip = BonePath::new(["root", "c0", "absent"]);
    assert!(matches!(
        missing.compile(&source, &target),
        Err(RetargetError::MissingBone {
            side: SkeletonSide::Source,
            ..
        })
    ));
    missing.chains[0].optional = true;
    // Under `Reject`, the skipped chain's targets count as explicitly optional.
    let map = missing.compile(&source, &target).unwrap();
    assert_eq!(
        map.bindings()
            .iter()
            .map(RetargetBone::target_bone)
            .collect::<Vec<_>>(),
        [0, 6]
    );
    // Without its target chain, no target bone is excused.
    missing.chains[0].target.tip = BonePath::new(["root", "c0", "absent"]);
    assert!(matches!(
        missing.compile(&source, &target),
        Err(RetargetError::UnmappedTarget { bone: 1 })
    ));

    let mut ambiguous_target = target.clone();
    ambiguous_target.bone_names[6] = "c0".into();
    let mut ambiguous = descriptor;
    ambiguous.mappings.pop();
    ambiguous.chains[0].optional = true;
    ambiguous.unmapped_bones = UnmappedBonePolicy::RestPose;
    assert!(matches!(
        ambiguous.compile(&source, &ambiguous_target),
        Err(RetargetError::AmbiguousBone {
            side: SkeletonSide::Target,
            ..
        })
    ));
}

#[test]
fn source_rest_gives_target_rest_for_longer_and_shorter_chains() {
    let short = [1.0, 0.6];
    let long = [0.3, 0.5, 0.4, 0.2];
    for (source_segments, target_segments) in [(&short[..], &long[..]), (&long[..], &short[..])] {
        let mut source = chain_skeleton(source_segments);
        let mut target = chain_skeleton(target_segments);
        for (bone, rest) in source.rest_pose.iter_mut().enumerate() {
            rest.rotation = Quat::from_rotation_x(0.2 * bone as f32);
        }
        for (bone, rest) in target.rest_pose.iter_mut().enumerate() {
            rest.rotation = Quat::from_rotation_z(-0.15 * bone as f32) * Quat::from_rotation_y(0.1);
            rest.scale = Vec3::splat(1.0 + 0.1 * bone as f32);
        }
        let mut descriptor = chain_descriptor(source_segments.len() + 1, target_segments.len() + 1);
        descriptor.rest_alignment = Quat::from_rotation_y(0.4);
        descriptor.chains[0].translation = RetargetTranslation::ScaledDelta;
        descriptor.chains[0].relative_scale = true;
        let map = descriptor.compile(&source, &target).unwrap();
        assert!(map.bones.iter().any(|bone| bone.blend.is_some()));
        let output = retarget(&map, &source, &target, &PoseBuffer::from_rest_pose(&source));
        for (actual, expected) in output.transforms.iter().zip(&target.rest_pose) {
            assert!(actual.translation.abs_diff_eq(expected.translation, 1e-5));
            assert!(
                same_rotation(actual.rotation, expected.rotation, 1e-5),
                "{actual:?} != {expected:?}"
            );
            assert!(actual.scale.abs_diff_eq(expected.scale, 1e-5));
        }
    }
}

#[test]
fn a_bent_source_chain_spreads_along_a_longer_target_chain() {
    let source = chain_skeleton(&[1.0, 1.0]);
    let mut target = chain_skeleton(&[0.4, 0.7, 0.5, 0.4]);
    for rest in &mut target.rest_pose[1..6] {
        rest.rotation = Quat::from_rotation_y(0.3);
    }
    let alignment = Quat::from_rotation_x(0.5);
    let mut descriptor = chain_descriptor(3, 5);
    descriptor.rest_alignment = alignment;
    let map = descriptor.compile(&source, &target).unwrap();
    let mut pose = PoseBuffer::from_rest_pose(&source);
    for transform in &mut pose.transforms[1..4] {
        transform.rotation = Quat::from_rotation_z(0.4);
    }
    let output = retarget(&map, &source, &target, &pose);
    let source_deltas: Vec<_> = model_deltas(&source, &pose)
        .into_iter()
        .map(|delta| alignment * delta * alignment.conjugate())
        .collect();
    let target_deltas = model_deltas(&target, &output);
    // The chain ends take the matching source ends' model-space bends.
    assert!(same_rotation(target_deltas[1], source_deltas[1], 1e-5));
    assert!(same_rotation(target_deltas[5], source_deltas[3], 1e-5));
    // Every bend stays about the aligned axis and grows from root to tip.
    let angles: Vec<f32> = target_deltas[1..6]
        .iter()
        .map(|&delta| {
            let about_z = alignment.conjugate() * delta * alignment;
            let about_z = if about_z.w < 0.0 { -about_z } else { about_z };
            assert!(
                about_z.x.abs() < 1e-5 && about_z.y.abs() < 1e-5,
                "{about_z:?}"
            );
            2.0 * about_z.z.atan2(about_z.w)
        })
        .collect();
    assert!(
        angles.windows(2).all(|pair| pair[0] < pair[1]),
        "{angles:?}"
    );
}

#[test]
fn proportional_chains_reproduce_bone_mappings_bit_for_bit() {
    // Tripled lengths, so the normalized parameters can differ by rounding.
    let segments = [0.7, 1.1, 0.4];
    let mut source = chain_skeleton(&segments);
    let mut target = chain_skeleton(&segments.map(|length| length * 3.0));
    for (bone, rest) in source.rest_pose.iter_mut().enumerate() {
        rest.rotation = Quat::from_rotation_z(0.3 * bone as f32);
    }
    for (bone, rest) in target.rest_pose.iter_mut().enumerate() {
        rest.rotation = Quat::from_rotation_y(0.2) * Quat::from_rotation_z(0.3 * bone as f32);
    }
    let mut chained = chain_descriptor(4, 4);
    chained.rest_alignment = Quat::from_rotation_y(0.3);
    chained.translation_scale = 3.0;
    chained.chains[0].translation = RetargetTranslation::ScaledDelta;
    chained.chains[0].relative_scale = true;
    let mut mapped = chained.clone();
    mapped.chains.clear();
    mapped
        .mappings
        .extend((0..4).map(|index| RetargetBoneMapping {
            translation: RetargetTranslation::ScaledDelta,
            relative_scale: true,
            ..bone_mapping(joint(index))
        }));
    let chain_map = chained.compile(&source, &target).unwrap();
    let bone_map = mapped.compile(&source, &target).unwrap();
    assert_eq!(
        crate::asset_codec::encode(&chain_map).unwrap(),
        crate::asset_codec::encode(&bone_map).unwrap()
    );
    let mut pose = PoseBuffer::from_rest_pose(&source);
    for (bone, transform) in pose.transforms.iter_mut().enumerate() {
        let bone = bone as f32;
        transform.rotation =
            Quat::from_rotation_z(0.2 + 0.1 * bone) * Quat::from_rotation_x(-0.3 * bone);
        transform.translation += Vec3::new(0.1, -0.05, 0.2) * bone;
        transform.scale = Vec3::splat(1.0 + 0.05 * bone);
    }
    let bits = |pose: PoseBuffer| {
        pose.transforms
            .iter()
            .flat_map(|transform| {
                transform
                    .translation
                    .to_array()
                    .into_iter()
                    .chain(transform.rotation.to_array())
                    .chain(transform.scale.to_array())
            })
            .map(f32::to_bits)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        bits(retarget(&chain_map, &source, &target, &pose)),
        bits(retarget(&bone_map, &source, &target, &pose))
    );
}

#[test]
fn chain_translation_and_scale_blend_each_source_delta() {
    let source = chain_skeleton(&[1.0, 1.0]);
    let target = chain_skeleton(&[0.5; 4]);
    let alignment = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
    let mut descriptor = chain_descriptor(3, 5);
    descriptor.rest_alignment = alignment;
    descriptor.translation_scale = 2.0;
    descriptor.chains[0].translation = RetargetTranslation::ScaledDelta;
    descriptor.chains[0].relative_scale = true;
    let offsets = [Vec3::X * 0.1, Vec3::Y * 0.3, Vec3::Z * 0.5];
    let scales = [1.0, 1.5, 2.0];
    let mut pose = PoseBuffer::from_rest_pose(&source);
    for ((transform, offset), scale) in pose.transforms[1..4].iter_mut().zip(offsets).zip(scales) {
        transform.translation += offset;
        transform.scale = Vec3::splat(scale);
    }
    let map = descriptor.compile(&source, &target).unwrap();
    let output = retarget(&map, &source, &target, &pose);
    // Target joints at 0, 1/4, 1/2, 3/4 and 1 of their chain sit at these
    // source joint positions.
    for (joint, position) in [0.0f32, 0.5, 1.0, 1.5, 2.0].into_iter().enumerate() {
        let first = position.floor() as usize;
        let second = (first + 1).min(2);
        let weight = position.fract();
        let offset = offsets[first].lerp(offsets[second], weight);
        let scale = scales[first] + (scales[second] - scales[first]) * weight;
        let bone = joint + 1;
        let actual = output.transforms[bone];
        let expected = target.rest_pose[bone].translation + alignment * offset * 2.0;
        assert!(
            actual.translation.abs_diff_eq(expected, 1e-5),
            "{bone}: {actual:?}"
        );
        assert!(actual.scale.abs_diff_eq(Vec3::splat(scale), 1e-5));
    }
    descriptor.chains[0].translation = RetargetTranslation::RestPose;
    descriptor.chains[0].relative_scale = false;
    let map = descriptor.compile(&source, &target).unwrap();
    let output = retarget(&map, &source, &target, &pose);
    for (actual, rest) in output.transforms[1..6].iter().zip(&target.rest_pose[1..6]) {
        assert_eq!(actual.translation, rest.translation);
        assert_eq!(actual.scale, rest.scale);
    }
}

#[test]
fn skipped_optional_chains_leave_their_targets_at_rest() {
    let source = chain_skeleton(&[1.0, 1.0]);
    let target = chain_skeleton(&[0.5; 4]);
    let mut pose = PoseBuffer::from_rest_pose(&source);
    pose.transforms[0].rotation = Quat::from_rotation_x(0.5);
    for transform in &mut pose.transforms[1..4] {
        transform.rotation = Quat::from_rotation_z(0.4);
    }
    pose.transforms[4].translation.x = 0.25;
    let mut descriptor = chain_descriptor(3, 5);
    descriptor.mappings[1].translation = RetargetTranslation::ScaledDelta;
    descriptor.chains[0].optional = true;
    let mut missing_source = descriptor.clone();
    missing_source.chains[0].source.tip = BonePath::new(["root", "c0", "absent"]);
    let mut missing_target = descriptor;
    missing_target.chains[0].target.tip = BonePath::new(["root", "c0", "absent"]);
    missing_target.unmapped_bones = UnmappedBonePolicy::RestPose;
    for descriptor in [missing_source, missing_target] {
        let map = descriptor.compile(&source, &target).unwrap();
        let output = retarget(&map, &source, &target, &pose);
        assert_eq!(output.transforms[1..6], target.rest_pose[1..6]);
        assert!(same_rotation(
            output.transforms[0].rotation,
            pose.transforms[0].rotation,
            1e-6
        ));
        assert!(
            output.transforms[6]
                .translation
                .abs_diff_eq(target.rest_pose[6].translation + Vec3::X * 0.25, 1e-6)
        );
    }
}

#[test]
fn root_motion_transfers_through_chain_ends_but_not_blended_bones() {
    let source = chain_skeleton(&[1.0, 1.0]);
    let target = chain_skeleton(&[0.5; 4]);
    let mut descriptor = chain_descriptor(3, 5);
    descriptor.translation_scale = 2.0;
    let delta = RootMotionDelta {
        translation: Vec3::X,
        rotation: Quat::from_rotation_y(0.3),
    };
    for (source_end, target_end) in [(0, 0), (2, 4)] {
        descriptor.root_motion = Some(RetargetRootMotion {
            source: joint(source_end),
            target: joint(target_end),
        });
        let map = descriptor.compile(&source, &target).unwrap();
        let transferred = map.transfer_root_motion(delta).unwrap();
        assert!(transferred.translation.abs_diff_eq(Vec3::X * 2.0, 1e-6));
        assert!(same_rotation(transferred.rotation, delta.rotation, 1e-6));
    }
    // The tip pair above, tampered into a blended bone after compiling.
    let mut tampered = descriptor.compile(&source, &target).unwrap();
    let tip = tampered
        .bones
        .iter_mut()
        .find(|bone| bone.target == 5)
        .unwrap();
    tip.blend = Some(RetargetBlend {
        source: 2,
        weight: 0.5,
        rotation_offset: tip.rotation_offset,
        translation_basis: tip.translation_basis,
    });
    assert!(matches!(
        tampered.validate(),
        Err(RetargetError::InvalidMap(_))
    ));
    // The target bone at 1/4 of its chain blends two source joints.
    descriptor.root_motion = Some(RetargetRootMotion {
        source: joint(0),
        target: joint(1),
    });
    assert!(matches!(
        descriptor.compile(&source, &target),
        Err(RetargetError::InvalidSetting {
            field: "root_motion",
            ..
        })
    ));
}

#[test]
fn lod_without_the_chain_tip_matches_the_full_sample_on_retained_bones() {
    let source = Arc::new(chain_skeleton(&[1.0, 1.0]));
    let target = Arc::new(chain_skeleton(&[0.5; 4]));
    let mut descriptor = chain_descriptor(3, 5);
    descriptor.chains[0].translation = RetargetTranslation::ScaledDelta;
    descriptor.chains[0].relative_scale = true;
    let map = Arc::new(descriptor.compile(&source, &target).unwrap());
    let mut clip = AnimationClip3D::new(descriptor.source_skeleton, 1.0, 30.0);
    for bone in 0..source.bone_count {
        let rest = source.rest_pose[bone as usize];
        clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
            bone_index: bone,
            translations: AnimationCurve::new(
                keys(rest.translation, rest.translation + Vec3::X * 0.3),
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(
                keys(
                    Quat::IDENTITY,
                    Quat::from_rotation_z(0.6) * Quat::from_rotation_x(0.2 * bone as f32),
                ),
                InterpolationMode::Linear,
            ),
            scales: AnimationCurve::new(
                keys(Vec3::ONE, Vec3::splat(1.2)),
                InterpolationMode::Linear,
            ),
        });
    }
    let loaded = LoadedClipSource::from_assets(
        Arc::new(clip),
        descriptor.target_skeleton,
        Some((map.clone(), source.clone())),
    )
    .unwrap();
    // Required c3 keeps its ancestors; the chain tip and the tail are culled.
    let lod = Arc::new(SkeletonLod::compile(&target, [4]).unwrap());
    assert_eq!(lod.bones(), [0, 1, 2, 3, 4]);
    // Source c2 stays only as the second source of target c3.
    let (source_lod, _) = map.project_lod(&source, &lod).unwrap();
    assert_eq!(source_lod.bones(), [0, 1, 2, 3]);
    let mut full_scratch = Default::default();
    let mut compact_scratch = Default::default();
    for time in [0.0, 0.3, 0.75, 1.0] {
        let mut full = PoseBuffer::new(0);
        let mut compact = PoseBuffer::new(0);
        loaded
            .sample(&target, time, &mut full, &mut full_scratch)
            .unwrap();
        loaded
            .sample_lod(&lod, time, &mut compact, &mut compact_scratch)
            .unwrap();
        assert_eq!(compact.transforms.len(), lod.bones().len());
        for (&bone, pose) in lod.bones().iter().zip(&compact.transforms) {
            let expected = full.transforms[bone as usize];
            assert!(pose.translation.abs_diff_eq(expected.translation, 1e-6));
            assert!(pose.rotation.abs_diff_eq(expected.rotation, 1e-6));
            assert!(pose.scale.abs_diff_eq(expected.scale, 1e-6));
        }
    }
}
