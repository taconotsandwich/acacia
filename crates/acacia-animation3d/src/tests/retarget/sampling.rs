use super::*;
use crate::clip::{AnimationClip3D, AnimationClipLoader3D, BoneTrack, LoopMode, RootMotionTrack};
#[cfg(feature = "authoring")]
use crate::clip_source::ClipSamplingScratch;
use crate::clip_source::{ClipSampleError, ClipSamplingContext, ClipSource};
use crate::curve::{AnimationCurve, InterpolationMode, Keyframe};
use crate::graph::eval::{ActiveMontageSample, EvalContext, evaluate_detailed};
use crate::graph::node::{BlendEntry1D, BlendEntry2D, GraphNode};
#[cfg(feature = "authoring")]
use crate::graph::node::{DEFAULT_STEERING_HALF_LIFE, MotionMatchConfig};
use crate::graph::parameter::{AnimationParameters, ParameterLayout};
#[cfg(feature = "authoring")]
use crate::motion_matching::builder::{MotionDatabaseBuildConfig, build_database};
#[cfg(feature = "authoring")]
use crate::motion_matching::database::MotionDatabase;
use crate::motion_matching::database::MotionDatabaseLoader;
#[cfg(feature = "authoring")]
use crate::motion_matching::features::FeatureWeights;
use crate::pose::{PoseArena, PoseBuffer};
use crate::skeleton::SkeletonLoader;
use crate::test_assets::load;
use acacia_ecs::Entity;
use acacia_loader::AssetServer;
use std::collections::HashMap;
use std::sync::Arc;

struct Fixture {
    target: Arc<Skeleton>,
    descriptor: RetargetMapDescriptor,
    server: AssetServer,
    clip: ClipSource,
}

fn fixture() -> Fixture {
    let source = skeleton();
    let mut target = skeleton();
    target.rest_pose[0].translation.x = 10.0;
    target.rest_pose[1].translation.y = 3.0;
    let mut descriptor = descriptor();
    descriptor.translation_scale = 2.0;
    descriptor.mappings[0].translation = RetargetTranslation::ScaledDelta;
    descriptor.root_motion = Some(RetargetRootMotion {
        source: BonePath::new(["root"]),
        target: BonePath::new(["root"]),
    });
    let map = descriptor.compile(&source, &target).unwrap();
    let map_id = AssetId::new();
    let clip_id = AssetId::new();
    let mut clip = AnimationClip3D::new(descriptor.source_skeleton, 1.0, 30.0);
    clip.loop_mode = LoopMode::Once;
    clip.tracks.resident_mut().unwrap().bones.push(BoneTrack {
        bone_index: 0,
        translations: AnimationCurve::new(
            vec![
                Keyframe {
                    time: 0.0,
                    value: Vec3::ZERO,
                },
                Keyframe {
                    time: 1.0,
                    value: Vec3::X * 4.0,
                },
            ],
            InterpolationMode::Linear,
        ),
        rotations: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
        scales: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
    });
    clip.root_motion = Some(RootMotionTrack {
        translations: AnimationCurve::new(
            vec![
                Keyframe {
                    time: 0.0,
                    value: Vec3::ZERO,
                },
                Keyframe {
                    time: 1.0,
                    value: Vec3::X * 2.0,
                },
            ],
            InterpolationMode::Linear,
        ),
        rotations: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
    });
    let mut server = AssetServer::new();
    server.register_loader(SkeletonLoader);
    server.register_loader(RetargetMapLoader);
    server.register_loader(AnimationClipLoader3D);
    server.register_loader(MotionDatabaseLoader);
    load(&mut server, descriptor.source_skeleton, &source);
    load(&mut server, descriptor.target_skeleton, &target);
    load(&mut server, map_id, &map);
    load(&mut server, clip_id, &clip);
    Fixture {
        target: Arc::new(target),
        descriptor,
        server,
        clip: ClipSource::retargeted(clip_id, map_id),
    }
}

fn context<'a>(
    fixture: &'a Fixture,
    montages: Option<&'a HashMap<String, Vec<ActiveMontageSample>>>,
) -> EvalContext<'a> {
    EvalContext {
        sampling: ClipSamplingContext::new(fixture.descriptor.target_skeleton, Default::default())
            .with_skeleton(fixture.target.clone()),
        delta_time: 0.5,
        skeleton: &fixture.target,
        asset_server: Some(&fixture.server),
        physics_world: None,
        entity_global: None,
        active_montages: montages,
        motion_match_lod_config: None,
        motion_match_lod_level: 0,
        motion_match_async_queries: None,
        entity: Entity::new(0, 1),
        frames_elapsed: 1,
    }
}

#[test]
fn clips_blend_spaces_and_montages_retarget_before_blending() {
    let fixture = fixture();
    let clip = fixture.clip;
    let mut layout = ParameterLayout::default();
    layout.float_names.insert("x".into(), 0);
    layout.float_names.insert("y".into(), 1);
    let params = AnimationParameters::new(&layout);
    let consumers = [
        GraphNode::SampleClip {
            clip,
            cursor_offset: 0,
            speed_param: None,
            out: 1,
        },
        GraphNode::BlendSpace1D {
            entries: vec![BlendEntry1D {
                position: 0.0,
                clip,
                cursor_offset: 0,
            }],
            param: 0,
            sync: None,
            out: 1,
        },
        GraphNode::BlendSpace2D {
            entries: vec![BlendEntry2D {
                position: [0.0, 0.0],
                clip,
                cursor_offset: 0,
            }],
            param_x: 0,
            param_y: 1,
            sync: None,
            out: 1,
        },
        GraphNode::MontageSlot {
            slot_name: "upper".into(),
            source: 0,
            out: 1,
            mask: None,
        },
    ];
    let montages = HashMap::from([(
        "upper".into(),
        vec![ActiveMontageSample {
            handle: acacia_core::playback::PlaybackHandle::from_raw(1),
            montage_id: acacia_core::AssetId::NIL,
            section: 0,
            clip,
            previous_cursor: 0.0,
            cursor: 0.5,
            left_section: None,
            weight: 1.0,
            root_motion: true,
        }],
    )]);
    for consumer in consumers {
        let mut arena = PoseArena::new(2, 3);
        let mut state = vec![0; 4];
        let result = evaluate_detailed(
            &[
                GraphNode::RestPose { out: 0 },
                consumer,
                GraphNode::Output { input: 1 },
            ],
            &mut state,
            &params,
            &mut arena,
            &context(&fixture, Some(&montages)),
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_eq!(result.output_slot, Some(1));
        assert!((arena.slot(1).transforms[0].translation.x - 14.0).abs() < 1e-5);
        assert_eq!(arena.slot(1).transforms[1].translation.y, 3.0);
        assert!((result.root_motion.translation.x - 2.0).abs() < 1e-5);
    }
    let source = fixture
        .server
        .get_handle::<AnimationClip3D>(clip.clip_id)
        .unwrap()
        .get()
        .unwrap();
    assert_eq!(
        source.tracks.resident().unwrap().bones[0]
            .translations
            .key(1)
            .unwrap()
            .value,
        Vec3::X * 4.0
    );
}

/// A motion database baked from the fixture's retargeted clip, loaded as `id`.
#[cfg(feature = "authoring")]
fn motion_database(fixture: &mut Fixture, id: AssetId) -> MotionDatabase {
    let config = MotionDatabaseBuildConfig {
        sample_rate: 2.0,
        pose_bones: vec!["root".into(), "arm".into(), "finger".into()],
        trajectory_times: vec![0.5],
        weights: FeatureWeights::default(),
    };
    let target_id = fixture.descriptor.target_skeleton;
    let loaded = fixture.clip.resolve(&fixture.server, target_id).unwrap();
    let database = build_database(
        target_id,
        &fixture.target,
        &[(fixture.clip, loaded)],
        &config,
    )
    .unwrap();
    load::<MotionDatabase>(&mut fixture.server, id, &database);
    database
}

#[cfg(feature = "authoring")]
fn motion_match(db_id: AssetId) -> [GraphNode; 2] {
    [
        GraphNode::MotionMatch {
            db_id,
            config: MotionMatchConfig {
                pose_weight: 1.0,
                trajectory_weight: 0.0,
                query_rate: 1,
                inertialize_duration: 0.0,
                change_threshold: 0.0,
                async_queries: false,
                desired_velocity_param: None,
                desired_facing_param: None,
                steering_half_life: DEFAULT_STEERING_HALF_LIFE,
            },
            state_offset: 0,
            out: 0,
        },
        GraphNode::Output { input: 0 },
    ]
}

#[test]
#[cfg(feature = "authoring")]
fn retargeted_database_features_and_runtime_sampling_use_target_space() {
    let mut fixture = fixture();
    let id = AssetId::new();
    let database = motion_database(&mut fixture, id);
    assert_eq!(database.clips, [fixture.clip]);
    assert!(database.schema.matches(&fixture.target));
    // Raw target-space values: bone 0 x and bone 1 y at 0.5 s, then the
    // retargeted root motion over the first 0.5 s.
    for (frame, dimension, group, expected) in [(1, 0, 0, 14.0), (1, 4, 0, 3.0), (0, 18, 2, 2.0)] {
        let raw = database.frame(frame).unwrap()[dimension] * database.schema.scales[group]
            + database.schema.mean[dimension];
        assert!((raw - expected).abs() < 1e-4, "{raw} != {expected}");
    }
    let mut arena = PoseArena::new(1, 3);
    let result = evaluate_detailed(
        &motion_match(id),
        &mut [0; 16],
        &AnimationParameters::new(&ParameterLayout::default()),
        &mut arena,
        &context(&fixture, None),
    );
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    assert_eq!(arena.slot(0).transforms[0].translation.x, 14.0);
}

#[test]
#[cfg(feature = "authoring")]
fn motion_matching_frames_hash_skeletons_only_on_first_use() {
    let mut fixture = fixture();
    let id = AssetId::new();
    motion_database(&mut fixture, id);
    let nodes = motion_match(id);
    let params = AnimationParameters::new(&ParameterLayout::default());
    let mut state = [0; 16];
    let mut arena = PoseArena::new(1, 3);
    let mut scratch = ClipSamplingScratch::default();
    let mut frame = || {
        // The entity's scratch carries over between frames, as in the systems.
        let context = EvalContext {
            sampling: ClipSamplingContext::new(
                fixture.descriptor.target_skeleton,
                std::mem::take(&mut scratch),
            )
            .with_skeleton(fixture.target.clone()),
            ..context(&fixture, None)
        };
        let hashed = hashes_during(|| {
            let result = evaluate_detailed(&nodes, &mut state, &params, &mut arena, &context);
            assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        });
        scratch = context.sampling.into_scratch();
        hashed
    };
    // The schema check and both retarget skeletons, on the first frame only.
    assert_eq!([frame(), frame(), frame(), frame()], [3, 0, 0, 0]);
}

#[test]
fn wrong_skeleton_without_a_map_does_not_advance_the_cursor() {
    let fixture = fixture();
    let mut state = [0; 4];
    let mut arena = PoseArena::new(1, 3);
    let result = evaluate_detailed(
        &[
            GraphNode::SampleClip {
                clip: fixture.clip.clip_id.into(),
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::Output { input: 0 },
        ],
        &mut state,
        &AnimationParameters::new(&ParameterLayout::default()),
        &mut arena,
        &context(&fixture, None),
    );
    assert!(matches!(
        result.diagnostics[0].error,
        ClipSampleError::MapRequired { .. }
    ));
    assert_eq!(state, [0; 4]);
    assert_eq!(arena.slot(0).transforms, fixture.target.rest_pose);
    assert!(result.sampled_clips.is_empty());
}

#[test]
fn reloaded_map_is_used_and_stale_target_is_rejected_without_partial_pose_writes() {
    let mut fixture = fixture();
    let mut scratch = Default::default();
    let mut pose = PoseBuffer::from_rest_pose(&fixture.target);
    fixture.descriptor.translation_scale = 3.0;
    let map = fixture
        .descriptor
        .compile(&skeleton(), &fixture.target)
        .unwrap();
    fixture
        .server
        .perform_reload(
            fixture.clip.retarget_map.unwrap(),
            &crate::asset_codec::encode(&map).unwrap(),
        )
        .unwrap();
    let loaded = fixture
        .clip
        .resolve(&fixture.server, fixture.descriptor.target_skeleton)
        .unwrap();
    loaded
        .sample(&fixture.target, 0.5, &mut pose, &mut scratch)
        .unwrap();
    assert_eq!(pose.transforms[0].translation.x, 16.0);
    let before = pose.transforms.clone();
    let mut changed = (*fixture.target).clone();
    changed.rest_pose[1].translation.y = 4.0;
    assert!(matches!(
        loaded.sample(&Arc::new(changed), 0.5, &mut pose, &mut scratch),
        Err(ClipSampleError::Retarget(RetargetError::SkeletonChanged {
            side: SkeletonSide::Target
        }))
    ));
    assert_eq!(pose.transforms, before);
}
