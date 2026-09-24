use super::*;
use crate::clip::{BoneTrack, LoopMode};
use crate::curve::{AnimationCurve, InterpolationMode, Keyframe};
use crate::graph::node::GraphNode;
use crate::graph::parameter::ParameterLayout;
use crate::skeleton::{BoneLodLevel, SkeletonLod};

#[path = "constraints.rs"]
mod constraints;
#[path = "crowd.rs"]
mod crowd;
#[path = "dependencies.rs"]
mod dependencies;
#[path = "derivation.rs"]
mod derivation;
#[path = "entity_bones.rs"]
mod entity_bones;
#[path = "mirror.rs"]
mod mirror;
#[path = "motion_database.rs"]
mod motion_database;
#[path = "outputs.rs"]
mod outputs;
#[path = "retarget_goals.rs"]
mod retarget_goals;
#[path = "sampling.rs"]
mod sampling;
#[path = "scene.rs"]
mod scene;
#[cfg(feature = "runtime-render")]
#[path = "view.rs"]
mod view;
#[path = "workload.rs"]
mod workload;

fn skeleton() -> Skeleton {
    let mut skeleton = Skeleton::new(
        ["root", "branch", "unused", "head", "finger"]
            .map(str::to_owned)
            .to_vec(),
        vec![-1, 0, 0, 1, 2],
        (0..5)
            .map(|bone| BoneTransform {
                translation: Vec3::Y * bone as f32,
                ..BoneTransform::IDENTITY
            })
            .collect(),
        vec![Mat4::IDENTITY; 5],
    );
    skeleton.bone_lods = vec![
        BoneLodLevel {
            required_bones: vec![3],
        },
        BoneLodLevel {
            required_bones: vec![4],
        },
    ];
    skeleton
}

/// Ten bones: the chains 1-2-3 and 4-5-6-7 and the leaves 8 and 9 hang from
/// the root. Level 1 requires bone 9 and level 2 bone 3.
fn body() -> Skeleton {
    let mut skeleton = Skeleton::new(
        (0..10).map(|bone| format!("bone_{bone}")).collect(),
        vec![-1, 0, 1, 2, 0, 4, 5, 6, 0, 0],
        (0..10)
            .map(|bone| BoneTransform {
                translation: Vec3::Y * bone as f32,
                ..BoneTransform::IDENTITY
            })
            .collect(),
        vec![Mat4::IDENTITY; 10],
    );
    skeleton.bone_lods = [9, 3]
        .map(|bone| BoneLodLevel {
            required_bones: vec![bone],
        })
        .to_vec();
    skeleton
}

fn clip(id: AssetId, offset: f32) -> AnimationClip3D {
    animated_clip(id, 5, offset)
}

/// Moves each of the first `bones` bones along +X from its index plus
/// `offset`, by 2 over the 2 second loop.
fn animated_clip(id: AssetId, bones: u16, offset: f32) -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(id, 2.0, 30.0);
    clip.loop_mode = LoopMode::Loop;
    for bone in 0..bones {
        clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
            bone_index: bone,
            translations: AnimationCurve::new(
                vec![
                    Keyframe {
                        time: 0.0,
                        value: Vec3::X * (bone as f32 + offset),
                    },
                    Keyframe {
                        time: 2.0,
                        value: Vec3::X * (bone as f32 + offset + 2.0),
                    },
                ],
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
            scales: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
        });
    }
    clip
}

fn graph(id: AssetId, clip: AssetId) -> AnimationGraph {
    AnimationGraph {
        skeleton_id: id,
        nodes: vec![
            GraphNode::SampleClip {
                clip: clip.into(),
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: vec![clip],
        max_concurrent_poses: 4,
        state_size: 4,
        state_metadata: Vec::new(),
    }
}

fn server(skeleton: &Skeleton, id: AssetId) -> AssetServer {
    let mut server = AssetServer::new();
    server.register_loader(crate::skeleton::SkeletonLoader);
    server.register_loader(crate::clip::AnimationClipLoader3D);
    server.register_loader(crate::clip::streaming::ClipSegmentLoader);
    crate::test_assets::load(&mut server, id, skeleton);
    server
}

fn evaluate(
    skeleton: &Arc<Skeleton>,
    graph: &AnimationGraph,
    animator: &mut Animator3D,
    scratch: &mut AnimationEntityEvaluationScratch,
    server: Option<&AssetServer>,
) -> (PoseOutput, SkinningData) {
    let mut pose = PoseOutput::new(skeleton.bone_count);
    let mut skinning = SkinningData {
        matrices: Vec::new(),
    };
    evaluate_single_entity_with_runtime(
        skeleton,
        graph,
        animator,
        AnimationEvalTargets {
            pose_output: &mut pose,
            skinning: &mut skinning,
            root_motion: None,
            morph_weights: None,
        },
        AnimationEvalOptions {
            dt: 0.125,
            asset_server: server,
        },
        Entity::new(0, 1),
        AnimationRuntimeInputs {
            skeleton_id: graph.skeleton_id,
            physics_world: None,
            entity_global: None,
            tag_events: None,
            motion_match_lod_level: animator.lod_level,
            motion_match_lod_config: None,
            motion_match_async_queries: None,
            scratch,
            prefetch: None,
            debug: None,
        },
    );
    (pose, skinning)
}

/// The original bones of the binding `scratch` evaluated with.
fn bound_bones(scratch: &AnimationEntityEvaluationScratch) -> Vec<u16> {
    let binding = scratch.binding.as_deref().unwrap();
    binding.as_ref().unwrap().bones.clone()
}

/// Whether every component of `a` is within 1e-6 of `b`'s.
fn near(a: &BoneTransform, b: &BoneTransform) -> bool {
    a.translation.abs_diff_eq(b.translation, 1e-6)
        && a.rotation.abs_diff_eq(b.rotation, 1e-6)
        && a.scale.abs_diff_eq(b.scale, 1e-6)
}

#[test]
fn parent_closed_layout_is_ordered_and_rejects_invalid_inputs() {
    let skeleton = skeleton();
    let lod = SkeletonLod::compile(&skeleton, [3, 3]).unwrap();
    assert_eq!(lod.bones(), [0, 1, 3]);
    assert_eq!(lod.skeleton().parent_indices, [-1, 0, 1]);
    assert_eq!(lod.index(3), Some(2));
    assert_eq!(lod.index(2), None);
    assert!(SkeletonLod::compile(&skeleton, [5]).is_err());
    let mut invalid = skeleton.clone();
    invalid.parent_indices[3] = 4;
    assert!(SkeletonLod::compile(&invalid, [3]).is_err());
    invalid.parent_indices[3] = -2;
    assert!(SkeletonLod::compile(&invalid, [3]).is_err());
    invalid.parent_indices.pop();
    assert!(SkeletonLod::compile(&invalid, [3]).is_err());
}

#[test]
fn runtime_samples_compact_pose_and_expands_only_at_output() {
    let skeleton = Arc::new(skeleton());
    let id = AssetId::new();
    let mut server = server(&skeleton, id);
    let clip = crate::test_assets::load(&mut server, AssetId::new(), &clip(id, 0.0));
    let graph = graph(id, clip.id());
    let mut animator = Animator3D::new(AssetId::new(), graph.state_size, &graph.parameter_layout);
    animator.lod_level = 1;
    let mut scratch = AnimationEntityEvaluationScratch::default();
    let (pose, skinning) = evaluate(
        &skeleton,
        &graph,
        &mut animator,
        &mut scratch,
        Some(&server),
    );
    assert_eq!(scratch.arena.slot(0).bone_count(), 3);
    assert_eq!(
        animator
            .graph_instance
            .runtime
            .previous_output_pose
            .as_ref()
            .unwrap()
            .bone_count(),
        3
    );
    assert_eq!(pose.local_transforms.len(), 5);
    for bone in [0, 1, 3] {
        assert_eq!(
            pose.local_transforms[bone].translation.x,
            bone as f32 + 0.125
        );
    }
    for bone in [2, 4] {
        assert_eq!(pose.local_transforms[bone], skeleton.rest_pose[bone]);
    }
    assert_eq!(
        skinning.matrices,
        crate::skinning::compute_skinning_matrices(&skeleton, &pose.local_transforms)
    );
    let layout = scratch.binding.clone().unwrap();
    evaluate(
        &skeleton,
        &graph,
        &mut animator,
        &mut scratch,
        Some(&server),
    );
    assert!(Arc::ptr_eq(&layout, scratch.binding.as_ref().unwrap()));
}

#[test]
fn equal_sized_lod_switch_remaps_history_by_identity_without_restarting_clock() {
    let skeleton = Arc::new(skeleton());
    let id = AssetId::new();
    let mut server = server(&skeleton, id);
    let clip = crate::test_assets::load(&mut server, AssetId::new(), &clip(id, 0.0));
    let graph = graph(id, clip.id());
    let mut animator = Animator3D::new(AssetId::new(), graph.state_size, &graph.parameter_layout);
    let mut scratch = AnimationEntityEvaluationScratch::default();
    animator.lod_level = 1;
    evaluate(
        &skeleton,
        &graph,
        &mut animator,
        &mut scratch,
        Some(&server),
    );
    animator.lod_level = 2;
    let (pose, _) = evaluate(
        &skeleton,
        &graph,
        &mut animator,
        &mut scratch,
        Some(&server),
    );
    assert_eq!(
        animator.graph_instance.runtime.pose_bones.as_deref(),
        Some([0, 2, 4].as_slice())
    );
    let previous = animator
        .graph_instance
        .runtime
        .previous_previous_output_pose
        .as_ref()
        .unwrap();
    assert_eq!(previous.transforms[0].translation.x, 0.125);
    assert_eq!(previous.transforms[1], skeleton.rest_pose[2]);
    assert_eq!(previous.transforms[2], skeleton.rest_pose[4]);
    assert_eq!(pose.local_transforms[4].translation.x, 4.25);
    assert_eq!(pose.local_transforms[3], skeleton.rest_pose[3]);
    animator.lod_level = 0;
    let (pose, _) = evaluate(
        &skeleton,
        &graph,
        &mut animator,
        &mut scratch,
        Some(&server),
    );
    assert_eq!(scratch.arena.slot(0).bone_count(), 5);
    assert_eq!(pose.local_transforms[3].translation.x, 3.375);
    assert_eq!(
        f32::from_le_bytes(animator.graph_instance.state[..4].try_into().unwrap()),
        0.375
    );
}

#[test]
fn empty_lod_and_missing_segments_do_not_restore_full_pose_work() {
    let mut skeleton = skeleton();
    skeleton.bone_lods[0].required_bones.clear();
    let skeleton = Arc::new(skeleton);
    let graph = graph(AssetId::new(), AssetId::new());
    let mut animator = Animator3D::new(AssetId::new(), graph.state_size, &graph.parameter_layout);
    animator.lod_level = 1;
    let mut scratch = AnimationEntityEvaluationScratch::default();
    let (pose, _) = evaluate(&skeleton, &graph, &mut animator, &mut scratch, None);
    assert_eq!(scratch.arena.slot(0).bone_count(), 0);
    assert_eq!(pose.local_transforms, skeleton.rest_pose);
    assert_eq!(
        f32::from_le_bytes(animator.graph_instance.state[..4].try_into().unwrap()),
        0.0
    );
}
