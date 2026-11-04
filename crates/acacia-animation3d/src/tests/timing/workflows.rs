use super::*;
use crate::clip_source::ClipSource;
use crate::graph::descriptor::{
    AnimationGraphDescriptor, AnimationMotionMatchDescriptor, AnimationNodeDescriptor,
    AnimationNodeId, encode_animation_graph_descriptor,
};
use crate::graph::node::{DEFAULT_STEERING_HALF_LIFE, MotionMatchConfig};
use crate::motion_matching::builder::{MotionDatabaseBuildConfig, build_database};
use crate::motion_matching::features::FeatureWeights;
use crate::motion_matching::query::query_database;
use crate::retarget::{
    BonePath, RetargetChain, RetargetChainMapping, RetargetGoal, RetargetGoalSpace,
    RetargetMapDescriptor, RetargetTranslation, UnmappedBonePolicy,
};

fn rig(lengths: &[f32]) -> Skeleton {
    let count = lengths.len() + 1;
    let rest = std::iter::once(0.0)
        .chain(lengths.iter().copied())
        .map(|length| BoneTransform {
            translation: Vec3::Y * length,
            ..BoneTransform::IDENTITY
        })
        .collect();
    Skeleton::new(
        (0..count).map(|bone| format!("segment-{bone}")).collect(),
        (0..count as i16).map(|bone| bone - 1).collect(),
        rest,
        vec![Mat4::IDENTITY; count],
    )
}

fn chain(skeleton: &Skeleton) -> RetargetChain {
    RetargetChain {
        root: BonePath::new([skeleton.bone_names[0].clone()]),
        tip: BonePath::new(skeleton.bone_names.clone()),
    }
}

/// A generated articulated tool, not a character rig: three source joints map
/// onto four target joints. Both workflows go through asset loaders and the
/// normal fixed-step animation schedule.
fn authored_scene(motion_matching: bool) -> (App, Entity) {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_plugin(AnimationRuntimePlugin);
    app.world.resource_mut::<FixedTimestep>().fixed_delta_secs = 0.1;
    let source_id = AssetId::new();
    let target_id = AssetId::new();
    let clip_id = AssetId::new();
    let map_id = AssetId::new();
    let source = rig(&[1.0, 1.0]);
    let target = rig(&[0.5, 0.6, 0.9]);
    let map = RetargetMapDescriptor {
        source_skeleton: source_id,
        target_skeleton: target_id,
        mappings: vec![],
        chains: vec![RetargetChainMapping {
            source: chain(&source),
            target: chain(&target),
            optional: false,
            translation: RetargetTranslation::RestPose,
            relative_scale: false,
            goal: Some(RetargetGoal {
                space: RetargetGoalSpace::ChainRoot,
                weight: 1.0,
            }),
        }],
        unmapped_bones: UnmappedBonePolicy::Reject,
        rest_alignment: Quat::IDENTITY,
        translation_scale: 1.0,
        root_motion: None,
    }
    .compile(&source, &target)
    .unwrap();
    let mut clip = AnimationClip3D::new(source_id, 1.0, 10.0);
    clip.loop_mode = LoopMode::Once;
    for (bone, angles) in [(0, [0.2, 0.8]), (1, [-0.8, -0.8])] {
        clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
            bone_index: bone,
            translations: AnimationCurve::new(vec![], InterpolationMode::Linear),
            rotations: AnimationCurve::new(
                vec![
                    Keyframe {
                        time: 0.0,
                        value: Quat::from_rotation_z(angles[0]),
                    },
                    Keyframe {
                        time: 1.0,
                        value: Quat::from_rotation_z(angles[1]),
                    },
                ],
                InterpolationMode::Linear,
            ),
            scales: AnimationCurve::new(vec![], InterpolationMode::Linear),
        });
    }
    let server = app.world.resource_mut::<AssetServer>();
    crate::test_assets::load(server, source_id, &source);
    let target_handle = crate::test_assets::load(server, target_id, &target);
    crate::test_assets::load(server, map_id, &map);
    crate::test_assets::load(server, clip_id, &clip);
    let clip_source = ClipSource::retargeted(clip_id, map_id);
    let node = if motion_matching {
        let loaded = clip_source.resolve(server, target_id).unwrap();
        let database = build_database(
            target_id,
            &target,
            &[(clip_source, loaded)],
            &MotionDatabaseBuildConfig {
                sample_rate: 10.0,
                pose_bones: vec!["segment-3".into()],
                trajectory_times: vec![0.2],
                weights: FeatureWeights::default(),
            },
        )
        .unwrap();
        assert_eq!(database.frame_count, 10);
        let config = MotionMatchConfig {
            pose_weight: 1.0,
            trajectory_weight: 1.0,
            query_rate: 2,
            inertialize_duration: 0.1,
            change_threshold: 0.0,
            async_queries: true,
            desired_velocity_param: None,
            desired_facing_param: None,
            steering_half_life: DEFAULT_STEERING_HALF_LIFE,
        };
        for frame in 0..database.frame_count as usize {
            let result =
                query_database(&database, database.frame(frame).unwrap(), 0, &config).unwrap();
            assert_eq!(result.cost, 0.0);
        }
        let database_id = AssetId::new();
        crate::test_assets::load(server, database_id, &database);
        AnimationNodeDescriptor::MotionMatch {
            id: AnimationNodeId(1),
            database_id,
            config: AnimationMotionMatchDescriptor {
                pose_weight: 1.0,
                trajectory_weight: 1.0,
                query_rate: 2,
                inertialize_duration: 0.1,
                change_threshold: 0.0,
                async_queries: true,
                desired_velocity_parameter: None,
                desired_facing_parameter: None,
                steering_half_life: DEFAULT_STEERING_HALF_LIFE,
            },
        }
    } else {
        AnimationNodeDescriptor::Clip {
            id: AnimationNodeId(1),
            clip: clip_source,
            speed_parameter: None,
        }
    };
    let descriptor = AnimationGraphDescriptor {
        source_nodes: Vec::new(),
        skeleton_id: target_id,
        parameters: vec![],
        slots: vec![],
        nodes: vec![node],
        output: AnimationNodeId(1),
    };
    let graph_id = AssetId::new();
    crate::test_assets::add_asset_catalog(
        server,
        &[(
            "project://tool.acaciadata",
            graph_id,
            AnimationGraph::TYPE_NAME,
        )],
    );
    let graph = server.load_from_bytes::<AnimationGraph>(
        graph_id,
        &encode_animation_graph_descriptor(&descriptor),
    );
    server.process_dependencies();
    assert_eq!(graph.state(), HandleState::Loaded, "{:?}", graph.error());
    let mut animator = Animator3D::from_graph_handle(graph);
    animator.update_mode = AnimationUpdateMode::Fixed;
    animator.root_motion_mode = RootMotionMode::None;
    let entity = app.world.spawn();
    app.world.insert(entity, animator);
    app.world.insert(
        entity,
        SkeletonRef {
            skeleton: target_handle,
        },
    );
    app.world.insert(entity, PoseOutput::new(target.bone_count));
    app.world.insert(entity, SkinningData { matrices: vec![] });
    app.world.insert(entity, LocalTransform3D::default());
    (app, entity)
}

#[test]
fn authored_retargeted_clips_and_baked_motion_databases_play_and_replay() {
    for motion_matching in [false, true] {
        let (mut app, entity) = authored_scene(motion_matching);
        for _ in 0..3 {
            tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        }
        let pose = app
            .world
            .get::<PoseOutput>(entity)
            .unwrap()
            .local_transforms
            .clone();
        assert_eq!(pose.len(), 4);
        assert!(
            pose.iter()
                .any(|bone| bone.rotation.angle_between(Quat::IDENTITY) > 0.1),
            "rest pose for motion_matching={motion_matching}"
        );
        if !motion_matching {
            let tip = pose
                .iter()
                .fold(Mat4::IDENTITY, |model, local| model * local.to_mat4())
                .w_axis
                .truncate();
            let expected =
                Quat::from_rotation_z(0.38) * Vec3::Y + Quat::from_rotation_z(-0.42) * Vec3::Y;
            assert!(
                tip.abs_diff_eq(expected, 0.001),
                "tip {tip}, expected {expected}"
            );
        }
        let mut saved = AnimationSnapshot::from_bytes(
            &AnimationSnapshot::capture(&app.world, entity)
                .unwrap()
                .to_bytes()
                .unwrap(),
        )
        .unwrap();
        let mut expected = Vec::new();
        for _ in 0..5 {
            tick(&mut app, 0.1, FrameExecution::UpdateOnly);
            expected.push(
                AnimationSnapshot::capture(&app.world, entity)
                    .unwrap()
                    .to_bytes()
                    .unwrap(),
            );
        }
        saved.restore(&mut app.world).unwrap();
        for frame in expected {
            app.world.resource::<MotionMatchAsyncQueries>().clear();
            tick(&mut app, 0.1, FrameExecution::UpdateOnly);
            assert_eq!(
                AnimationSnapshot::capture(&app.world, entity)
                    .unwrap()
                    .to_bytes()
                    .unwrap(),
                frame
            );
        }
    }
}
