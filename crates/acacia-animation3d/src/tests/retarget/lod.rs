use super::*;
use crate::clip::{AnimationClip3D, BoneTrack};
use crate::clip_source::LoadedClipSource;
use crate::curve::{AnimationCurve, InterpolationMode, Keyframe};
use crate::pose::PoseBuffer;
use crate::skeleton::SkeletonLod;
use std::sync::Arc;

#[test]
fn compact_retarget_preserves_ancestor_rotations_rest_offsets_and_scale() {
    let source = Arc::new(skeleton());
    let mut target = skeleton();
    target.rest_pose[0].rotation = Quat::from_rotation_z(0.4);
    target.rest_pose[1].translation *= 3.0;
    target.rest_pose[1].rotation = Quat::from_rotation_y(-0.6);
    let target = Arc::new(target);
    let mut descriptor = descriptor();
    descriptor.translation_scale = 2.0;
    descriptor.rest_alignment = Quat::from_rotation_x(0.3);
    for mapping in &mut descriptor.mappings {
        mapping.translation = RetargetTranslation::ScaledDelta;
        mapping.relative_scale = true;
    }
    let map = Arc::new(descriptor.compile(&source, &target).unwrap());
    let mut clip = AnimationClip3D::new(descriptor.source_skeleton, 1.0, 30.0);
    for bone in 0..3 {
        clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
            bone_index: bone,
            translations: AnimationCurve::new(
                vec![
                    Keyframe {
                        time: 0.0,
                        value: Vec3::X * (bone as f32 + 0.2),
                    },
                    Keyframe {
                        time: 1.0,
                        value: Vec3::Y * (bone as f32 + 0.7),
                    },
                ],
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(
                vec![
                    Keyframe {
                        time: 0.0,
                        value: Quat::from_rotation_y(0.1 * bone as f32),
                    },
                    Keyframe {
                        time: 1.0,
                        value: Quat::from_rotation_z(0.8),
                    },
                ],
                InterpolationMode::Linear,
            ),
            scales: AnimationCurve::new(
                vec![Keyframe {
                    time: 0.0,
                    value: Vec3::splat(1.1),
                }],
                InterpolationMode::Linear,
            ),
        });
    }
    let loaded = LoadedClipSource::from_assets(
        Arc::new(clip.compressed(&Default::default()).unwrap()),
        descriptor.target_skeleton,
        Some((map.clone(), source.clone())),
    )
    .unwrap();
    let lod = Arc::new(SkeletonLod::compile(&target, [1]).unwrap());
    let (source_lod, _) = map.project_lod(&source, &lod).unwrap();
    assert_eq!(source_lod.bones(), [0, 1]);
    let mut full_scratch = Default::default();
    let mut compact_scratch = Default::default();
    for time in [0.0, 0.11, 0.7, 0.5, 0.99, -0.3, 4.2] {
        let mut full = PoseBuffer::from_rest_pose(&target);
        let mut compact = PoseBuffer::new(lod.skeleton().bone_count);
        loaded
            .sample(&target, time, &mut full, &mut full_scratch)
            .unwrap();
        loaded
            .sample_lod(&lod, time, &mut compact, &mut compact_scratch)
            .unwrap();
        for (&bone, pose) in lod.bones().iter().zip(&compact.transforms) {
            let expected = full.transforms[bone as usize];
            assert!(pose.translation.abs_diff_eq(expected.translation, 1e-6));
            assert!(pose.rotation.abs_diff_eq(expected.rotation, 1e-6));
            assert!(pose.scale.abs_diff_eq(expected.scale, 1e-6));
        }
    }
}

#[test]
fn unmapped_or_empty_target_lod_uses_rest_without_retargeting_unused_source_bones() {
    let source = Arc::new(skeleton());
    let target = skeleton();
    let mut descriptor = descriptor();
    descriptor.mappings.clear();
    descriptor.unmapped_bones = UnmappedBonePolicy::RestPose;
    let map = Arc::new(descriptor.compile(&source, &target).unwrap());
    let loaded = LoadedClipSource::from_assets(
        Arc::new(AnimationClip3D::new(descriptor.source_skeleton, 1.0, 30.0)),
        descriptor.target_skeleton,
        Some((map, source)),
    )
    .unwrap();
    for required in [vec![1], vec![]] {
        let lod = Arc::new(SkeletonLod::compile(&target, required).unwrap());
        let mut output = PoseBuffer::new(lod.skeleton().bone_count);
        loaded
            .sample_lod(&lod, 0.5, &mut output, &mut Default::default())
            .unwrap();
        assert_eq!(output.transforms, lod.skeleton().rest_pose);
    }
}
