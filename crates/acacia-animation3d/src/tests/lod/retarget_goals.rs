use super::*;
use crate::clip_source::ClipSource;
use crate::retarget::{
    BonePath, RetargetBoneMapping, RetargetChain, RetargetChainMapping, RetargetGoal,
    RetargetGoalSpace, RetargetMapDescriptor, RetargetMapLoader, RetargetTranslation,
    UnmappedBonePolicy,
};
use glam::Quat;

/// `root` with `tail` below it and the joints `c0`, `c1` and `c2` up +Y: `c0`
/// one above the root, then each the next of `segments` further. `extra`
/// adds a leaf below the tail.
fn limb(segments: [f32; 2], extra: bool) -> Skeleton {
    let mut names = ["root", "tail", "c0", "c1", "c2"]
        .map(str::to_owned)
        .to_vec();
    let mut parents = vec![-1, 0, 0, 2, 3];
    let mut offsets = vec![
        Vec3::ZERO,
        -Vec3::Y,
        Vec3::Y,
        Vec3::Y * segments[0],
        Vec3::Y * segments[1],
    ];
    if extra {
        names.push("extra".to_owned());
        parents.push(1);
        offsets.push(-Vec3::Y);
    }
    let count = names.len();
    let rest = offsets
        .into_iter()
        .map(|translation| BoneTransform {
            translation,
            ..BoneTransform::IDENTITY
        })
        .collect();
    Skeleton::new(names, parents, rest, vec![Mat4::IDENTITY; count])
}

fn path(names: &[&str]) -> BonePath {
    BonePath::new(names.iter().copied())
}

/// A source limb of even segments, a target limb of uneven ones whose level 1
/// requires only its tail, and a map from the first, the skeleton asset
/// `source`, onto the second, `target`, whose goal puts the target chain's
/// tip at the source chain's.
pub(super) fn limbs(
    source: AssetId,
    target: AssetId,
) -> (Skeleton, Skeleton, RetargetMapDescriptor) {
    let mut target_limb = limb([0.6, 1.4], true);
    target_limb.bone_lods = vec![BoneLodLevel {
        required_bones: vec![1],
    }];
    let mapping = |names: &[&str]| RetargetBoneMapping {
        source: path(names),
        target: path(names),
        optional: false,
        translation: RetargetTranslation::RestPose,
        relative_scale: false,
    };
    let chain = RetargetChain {
        root: path(&["root", "c0"]),
        tip: path(&["root", "c0", "c1", "c2"]),
    };
    let descriptor = RetargetMapDescriptor {
        source_skeleton: source,
        target_skeleton: target,
        mappings: vec![mapping(&["root"]), mapping(&["root", "tail"])],
        chains: vec![RetargetChainMapping {
            source: chain.clone(),
            target: chain,
            optional: false,
            translation: RetargetTranslation::RestPose,
            relative_scale: false,
            goal: Some(RetargetGoal {
                space: RetargetGoalSpace::Model,
                weight: 1.0,
            }),
        }],
        unmapped_bones: UnmappedBonePolicy::RestPose,
        rest_alignment: Quat::IDENTITY,
        translation_scale: 1.0,
        root_motion: None,
    };
    (limb([1.0, 1.0], false), target_limb, descriptor)
}

fn model_position(skeleton: &Skeleton, pose: &[BoneTransform], bone: usize) -> Vec3 {
    let mut models: Vec<Mat4> = Vec::with_capacity(pose.len());
    for (transform, &parent) in pose.iter().zip(&skeleton.parent_indices) {
        let parent = usize::try_from(parent).map_or(Mat4::IDENTITY, |parent| models[parent]);
        models.push(parent * transform.to_mat4());
    }
    models[bone].w_axis.truncate()
}

#[test]
fn retarget_goal_chain_the_level_omits_reaches_its_goal() {
    let (source_id, target_id) = (AssetId::new(), AssetId::new());
    let (source, target, descriptor) = limbs(source_id, target_id);
    let target = Arc::new(target);
    let mut server = server(&target, target_id);
    server.register_loader(RetargetMapLoader);
    crate::test_assets::load(&mut server, source_id, &source);
    let map = crate::test_assets::load(
        &mut server,
        AssetId::new(),
        &descriptor.compile(&source, &target).unwrap(),
    );
    // The source chain bends at c0 and back at c1.
    let mut clip = AnimationClip3D::new(source_id, 2.0, 30.0);
    for (bone, angle) in [(2, 0.4), (3, -1.2)] {
        clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
            bone_index: bone,
            translations: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
            rotations: AnimationCurve::new(
                vec![Keyframe {
                    time: 0.0,
                    value: Quat::from_rotation_z(angle),
                }],
                InterpolationMode::Linear,
            ),
            scales: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
        });
    }
    let clip = crate::test_assets::load(&mut server, AssetId::new(), &clip);
    let mut graph = graph(target_id, clip.id());
    graph.nodes[0] = GraphNode::SampleClip {
        clip: ClipSource::retargeted(clip.id(), map.id()),
        cursor_offset: 0,
        speed_param: None,
        out: 0,
    };
    let run = |lod| {
        let mut animator =
            Animator3D::new(AssetId::new(), graph.state_size, &graph.parameter_layout);
        animator.lod_level = lod;
        let mut scratch = AnimationEntityEvaluationScratch::default();
        let (pose, _) = evaluate(&target, &graph, &mut animator, &mut scratch, Some(&server));
        (pose, scratch)
    };
    let (full, _) = run(0);
    let (compact, scratch) = run(1);
    let goal =
        Vec3::Y + Quat::from_rotation_z(0.4) * Vec3::Y + Quat::from_rotation_z(-0.8) * Vec3::Y;
    let tip = model_position(&target, &compact.local_transforms, 4);
    assert!(
        tip.abs_diff_eq(goal, 1e-3),
        "the tip reached {tip}, not the goal {goal}"
    );
    for bone in 0..5 {
        assert!(
            near(
                &compact.local_transforms[bone],
                &full.local_transforms[bone]
            ),
            "bone {bone}: {:?} at full detail, {:?} at level 1",
            full.local_transforms[bone],
            compact.local_transforms[bone]
        );
    }
    assert_eq!(compact.local_transforms[5], target.rest_pose[5]);
    assert_eq!(bound_bones(&scratch), [0, 1, 2, 3, 4]);
}
