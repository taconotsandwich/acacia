//! The MotionMatch node against a database baked by the builder: the runtime
//! query must encode exactly what the bake stored for the same pose and motion.

use super::*;
use crate::clip::{AnimationClipLoader3D, BoneTrack, RootMotionTrack};
use crate::clip_source::ClipSamplingScratch;
use crate::curve::{AnimationCurve, InterpolationMode, Keyframe};
use crate::motion_matching::async_query::MotionMatchRequest;
use crate::motion_matching::builder::{MotionDatabaseBuildConfig, build_database};
use crate::motion_matching::database::MotionDatabaseLoader;
use crate::motion_matching::features::FeatureWeights;
use crate::skeleton::SkeletonLoader;
use crate::test_assets::load;
use serde::Serialize;
use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::Arc;

mod async_acceptance;
mod debug;
mod steering;
mod stored_state;

const DURATION: f32 = 2.0;
const SAMPLE_RATE: f32 = 20.0;
const HEAD: u16 = 3;
const LEFT_FOOT: u16 = 6;
const RIGHT_FOOT: u16 = 7;
const WALK: u16 = 0;
const STRAFE: u16 = 1;
const TURN: u16 = 2;
const WIDE: u16 = 3;
/// A cost this small means the query and the frame encode the same pose and motion.
const SAME: f32 = 1e-6;
/// Where each foot slides between over a clip, unless a clip says otherwise.
const STRIDE: [(Vec3, Vec3); 2] = [
    (Vec3::new(-0.2, -1.0, 0.3), Vec3::new(-0.2, -1.0, -0.3)),
    (Vec3::new(0.2, -1.0, -0.3), Vec3::new(0.2, -1.0, 0.3)),
];

struct Fixture {
    skeleton_id: AssetId,
    skeleton: Skeleton,
    server: AssetServer,
    database_id: AssetId,
    database: MotionDatabase,
}

/// What the runtime remembers of an entity that played a clip up to a time:
/// its last two output poses and global transforms, one step apart.
struct History {
    pose: PoseBuffer,
    previous: PoseBuffer,
    global: Mat4,
    previous_global: Mat4,
}

fn skeleton() -> Skeleton {
    let bones: [(&str, i16, Vec3); 8] = [
        ("root", -1, Vec3::ZERO),
        ("hips", 0, Vec3::Y),
        ("spine", 1, Vec3::new(0.0, 0.3, 0.0)),
        ("head", 2, Vec3::new(0.0, 0.4, 0.0)),
        ("left_hand", 2, Vec3::new(-0.5, 0.2, 0.0)),
        ("right_hand", 2, Vec3::new(0.5, 0.2, 0.0)),
        ("left_foot", 1, Vec3::new(-0.2, -1.0, 0.0)),
        ("right_foot", 1, Vec3::new(0.2, -1.0, 0.0)),
    ];
    Skeleton::new(
        bones.iter().map(|(name, _, _)| name.to_string()).collect(),
        bones.iter().map(|(_, parent, _)| *parent).collect(),
        bones
            .iter()
            .map(|(_, _, offset)| BoneTransform {
                translation: *offset,
                ..BoneTransform::IDENTITY
            })
            .collect(),
        vec![Mat4::IDENTITY; bones.len()],
    )
}

fn linear<T: Serialize>(from: T, to: T) -> AnimationCurve<T> {
    AnimationCurve::new(
        vec![
            Keyframe {
                time: 0.0,
                value: from,
            },
            Keyframe {
                time: DURATION,
                value: to,
            },
        ],
        InterpolationMode::Linear,
    )
}

/// A clip whose root travels `travel` and turns `turn` radians about +Y over
/// its duration while each foot slides between two local positions.
fn clip(skeleton_id: AssetId, travel: Vec3, turn: f32, feet: [(Vec3, Vec3); 2]) -> AnimationClip3D {
    let mut clip = AnimationClip3D::new(skeleton_id, DURATION, 30.0);
    let tracks = &mut clip.tracks.resident_mut().unwrap().bones;
    for (bone_index, (from, to)) in [LEFT_FOOT, RIGHT_FOOT].into_iter().zip(feet) {
        tracks.push(BoneTrack {
            bone_index,
            translations: linear(from, to),
            rotations: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
            scales: AnimationCurve::new(Vec::new(), InterpolationMode::Linear),
        });
    }
    clip.root_motion = Some(RootMotionTrack {
        translations: linear(Vec3::ZERO, travel),
        rotations: linear(Quat::IDENTITY, Quat::from_rotation_y(turn)),
    });
    clip
}

fn fixture() -> Fixture {
    let skeleton_id = AssetId::new();
    let wide = [
        (Vec3::new(-0.4, -1.0, 0.3), Vec3::new(-0.4, -0.8, -0.3)),
        (Vec3::new(0.4, -0.8, -0.3), Vec3::new(0.4, -1.0, 0.3)),
    ];
    // In clip index order: WALK, STRAFE, TURN, WIDE.
    fixture_of(
        skeleton_id,
        [
            clip(skeleton_id, Vec3::Z * 3.0, 0.0, STRIDE),
            clip(skeleton_id, Vec3::X * 3.0, 0.0, STRIDE),
            clip(skeleton_id, Vec3::ZERO, 1.0, STRIDE),
            clip(skeleton_id, Vec3::Z * 3.0, 0.0, wide),
        ],
    )
}

/// A database baked from `clips`, in clip index order, for the test skeleton
/// registered as `skeleton_id`.
fn fixture_of(skeleton_id: AssetId, clips: impl IntoIterator<Item = AnimationClip3D>) -> Fixture {
    let skeleton = skeleton();
    let mut server = AssetServer::new();
    server.register_loader(AnimationClipLoader3D);
    server.register_loader(MotionDatabaseLoader);
    server.register_loader(SkeletonLoader);
    load(&mut server, skeleton_id, &skeleton);
    let sources: Vec<ClipSource> = clips
        .into_iter()
        .map(|clip| {
            let id = AssetId::new();
            load(&mut server, id, &clip);
            id.into()
        })
        .collect();
    let config = MotionDatabaseBuildConfig {
        sample_rate: SAMPLE_RATE,
        pose_bones: vec!["right_foot".into(), "left_foot".into()],
        trajectory_times: vec![0.1, 0.3],
        weights: FeatureWeights {
            pose_positions: 1.0,
            pose_velocities: 0.5,
            trajectory_positions: 2.0,
            trajectory_facings: 1.5,
        },
    };
    let database = {
        let clips: Vec<_> = sources
            .iter()
            .map(|source| (*source, source.resolve(&server, skeleton_id).unwrap()))
            .collect();
        build_database(skeleton_id, &skeleton, &clips, &config).unwrap()
    };
    let database_id = AssetId::new();
    load(&mut server, database_id, &database);
    Fixture {
        skeleton_id,
        skeleton,
        server,
        database_id,
        database,
    }
}

impl Fixture {
    fn context<'a>(&'a self, skeleton: &'a Skeleton, global: Mat4) -> EvalContext<'a> {
        EvalContext {
            sampling: ClipSamplingContext::new(self.skeleton_id, Default::default()),
            delta_time: 1.0 / SAMPLE_RATE,
            asset_server: Some(&self.server),
            entity_global: Some(global),
            ..make_ctx(skeleton)
        }
    }

    fn pose(&self, clip: u16, time: f32) -> PoseBuffer {
        let source = self.database.clips[clip as usize]
            .resolve(&self.server, self.skeleton_id)
            .unwrap();
        let mut pose = PoseBuffer::from_rest_pose(&self.skeleton);
        source
            .sample(
                &Arc::new(self.skeleton.clone()),
                time,
                &mut pose,
                &mut ClipSamplingScratch::default(),
            )
            .unwrap();
        pose
    }

    /// The history of an entity that reached `global` by playing `clip` up to `time`.
    fn history(&self, clip: u16, time: f32, global: Mat4) -> History {
        let dt = 1.0 / SAMPLE_RATE;
        let step = self.database.clips[clip as usize]
            .resolve(&self.server, self.skeleton_id)
            .unwrap()
            .root_motion_delta(time - dt, time)
            .unwrap();
        History {
            pose: self.pose(clip, time),
            previous: self.pose(clip, time - dt),
            global,
            previous_global: global
                * Mat4::from_rotation_translation(step.rotation, step.translation).inverse(),
        }
    }

    /// The query the MotionMatch node builds from `history`.
    fn query(&self, history: &History) -> Vec<f32> {
        motion_query(
            &self.context(&self.skeleton, history.global),
            &self.database.schema,
            &config(false),
            &AnimationParameters::new(&ParameterLayout::default()),
            &history.pose,
            Some(&history.previous),
            Some(history.previous_global),
        )
    }

    /// Play the node once from `history`: the selected clip and the advanced cursor.
    fn select(&self, history: &History) -> (u16, f32) {
        let mut instance = history.instance();
        let context = self.context(&self.skeleton, history.global);
        let (_, result) = play(&nodes(self.database_id, false), &mut instance, &context);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        (
            read_u16(&instance.state, MOTION_MATCH_CLIP_OFFSET),
            read_f32(&instance.state, MOTION_MATCH_CURSOR_OFFSET),
        )
    }
}

impl History {
    fn instance(&self) -> GraphInstance {
        let mut instance = GraphInstance::new(AssetId::NIL, 16);
        let runtime = &mut instance.runtime;
        runtime.previous_output_pose = Some(self.pose.clone());
        runtime.previous_previous_output_pose = Some(self.previous.clone());
        runtime.previous_entity_global = Some(self.previous_global);
        instance
    }
}

fn config(async_queries: bool) -> MotionMatchConfig {
    MotionMatchConfig {
        pose_weight: 1.0,
        trajectory_weight: 1.0,
        query_rate: 1,
        inertialize_duration: 0.0,
        change_threshold: 0.0,
        async_queries,
        desired_velocity_param: None,
        desired_facing_param: None,
        steering_half_life: DEFAULT_STEERING_HALF_LIFE,
    }
}

fn nodes(database: AssetId, async_queries: bool) -> [GraphNode; 2] {
    [
        GraphNode::MotionMatch {
            db_id: database,
            config: config(async_queries),
            state_offset: 0,
            out: 0,
        },
        GraphNode::Output { input: 0 },
    ]
}

/// Evaluate `nodes` once; returns the output pose and the result.
fn play(
    nodes: &[GraphNode],
    instance: &mut GraphInstance,
    context: &EvalContext,
) -> (Vec<BoneTransform>, EvalResult) {
    let mut arena = PoseArena::new(1, context.skeleton.bone_count);
    let result = evaluate_detailed_with_instance(
        nodes,
        instance,
        &AnimationParameters::new(&ParameterLayout::default()),
        &mut arena,
        context,
    );
    (arena.slot(0).transforms.clone(), result)
}

#[test]
fn baked_frames_come_back_at_zero_cost() {
    let fixture = fixture();
    let db = &fixture.database;
    for clip in [WALK, STRAFE, TURN, WIDE] {
        for near in [0.5, 1.3] {
            let time = db.clip_times[nearest_frame(db, clip, near).unwrap()];
            let history = fixture.history(clip, time, Mat4::IDENTITY);
            let found = query_database(db, &fixture.query(&history), 0, &config(false)).unwrap();
            assert_eq!((found.clip_index, found.time), (clip, time));
            assert!(
                found.cost < SAME,
                "clip {clip} at {time}: cost {}",
                found.cost
            );
            // The node builds the same query from its runtime history and plays that frame.
            assert_eq!(fixture.select(&history), (clip, time + 1.0 / SAMPLE_RATE));
        }
    }
}

#[test]
fn runtime_queries_read_the_schema_bones() {
    let fixture = fixture();
    let db = &fixture.database;
    assert_eq!(db.schema.pose_bones, [RIGHT_FOOT, LEFT_FOOT]);
    let context = fixture.context(&fixture.skeleton, Mat4::IDENTITY);
    let params = AnimationParameters::new(&ParameterLayout::default());
    let query = |pose: &PoseBuffer| {
        motion_query(
            &context,
            &db.schema,
            &config(false),
            &params,
            pose,
            None,
            None,
        )
    };
    let pose = fixture.pose(WALK, 0.5);
    let still = query(&pose);
    assert_eq!(still.len(), db.schema.dimension());
    // Bones the old fixed layout read (0..6) but the schema leaves out stay out of the query.
    let mut moved = pose.clone();
    for bone in HEAD..LEFT_FOOT {
        moved.transforms[bone as usize].translation += Vec3::splat(0.25);
    }
    assert_eq!(query(&moved), still);
    // A schema bone enters it in its schema slot: the left foot's x is the fourth feature.
    moved.transforms[LEFT_FOOT as usize].translation.x += 0.25;
    let changed: Vec<usize> = query(&moved)
        .iter()
        .zip(&still)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(index, _)| index)
        .collect();
    assert_eq!(changed, [3]);

    // WIDE differs from WALK only in the feet: to a reader of bones 0..6 the
    // two are one motion, and WALK, listed first, would win the tie.
    let time = db.clip_times[nearest_frame(db, WIDE, 1.0).unwrap()];
    let wide = fixture.history(WIDE, time, Mat4::IDENTITY);
    let walk = fixture.history(WALK, time, Mat4::IDENTITY);
    assert_eq!(wide.pose.transforms[..6], walk.pose.transforms[..6]);
    assert_eq!(wide.previous_global, walk.previous_global);
    assert_eq!(fixture.select(&wide).0, WIDE);
}

#[test]
fn queries_are_expressed_in_the_entity_frame() {
    let fixture = fixture();
    let db = &fixture.database;
    let time = db.clip_times[nearest_frame(db, WALK, 0.5).unwrap()];
    let facing_z = fixture.query(&fixture.history(WALK, time, Mat4::IDENTITY));
    // Walking forward while facing +X moves along world +X, as STRAFE does
    // facing +Z: only a query in the entity frame tells the two apart.
    for yaw in [FRAC_PI_2, PI, -2.3] {
        let global =
            Mat4::from_rotation_translation(Quat::from_rotation_y(yaw), Vec3::new(4.0, 0.5, -2.0));
        let history = fixture.history(WALK, time, global);
        let query = fixture.query(&history);
        assert!(
            query
                .iter()
                .zip(&facing_z)
                .all(|(a, b)| (a - b).abs() < 1e-4),
            "yaw {yaw}: {query:?} != {facing_z:?}"
        );
        let found = query_database(db, &query, 0, &config(false)).unwrap();
        assert_eq!((found.clip_index, found.time), (WALK, time), "yaw {yaw}");
        assert!(found.cost < SAME, "yaw {yaw}: cost {}", found.cost);
        assert_eq!(fixture.select(&history).0, WALK, "yaw {yaw}");
    }
}

#[test]
fn databases_baked_for_another_hierarchy_are_unbound() {
    let fixture = fixture();
    let history = fixture.history(WALK, 0.5, Mat4::IDENTITY);
    let mut renamed = fixture.skeleton.clone();
    renamed.bone_names[HEAD as usize] = "skull".into();
    let mut longer = fixture.skeleton.clone();
    longer.rest_pose[LEFT_FOOT as usize].translation.y = -1.1;
    for skeleton in [renamed, longer] {
        let play_with = |database: AssetId| {
            let mut instance = history.instance();
            let context = fixture.context(&skeleton, history.global);
            let (pose, result) = play(&nodes(database, false), &mut instance, &context);
            (instance.state, pose, result)
        };
        let (missing_state, missing_pose, missing) = play_with(AssetId::new());
        let (state, pose, result) = play_with(fixture.database_id);
        assert!(missing.diagnostics.is_empty(), "{:?}", missing.diagnostics);
        assert!(
            matches!(
                result.diagnostics.as_slice(),
                [ClipSampleDiagnostic {
                    clip: None,
                    error: ClipSampleError::MotionDatabaseSkeleton { database, skeleton: baked },
                }] if *database == fixture.database_id && *baked == fixture.skeleton_id
            ),
            "{:?}",
            result.diagnostics
        );
        // Otherwise it is the missing-database path: rest pose, no motion, state untouched.
        assert_eq!(state, missing_state);
        assert_eq!(state, [0; 16]);
        assert_eq!(pose, missing_pose);
        assert_eq!(pose, skeleton.rest_pose);
        assert!(result.sampled_clips.is_empty());
        assert_eq!(result.root_motion.translation, Vec3::ZERO);
    }
}

#[test]
fn pending_queries_of_another_length_are_dropped() {
    let fixture = fixture();
    let dimension = fixture.database.schema.dimension();
    let history = fixture.history(WALK, 0.5, Mat4::IDENTITY);
    let queries = MotionMatchAsyncQueries::default();
    let graph = nodes(fixture.database_id, true);
    let context = || EvalContext {
        motion_match_async_queries: Some(&queries),
        ..fixture.context(&fixture.skeleton, history.global)
    };
    for length in [0, dimension - 1, dimension + 3] {
        let mut instance = history.instance();
        instance.runtime.pending_motion_queries.insert(
            0,
            MotionMatchRequest {
                database_id: fixture.database_id,
                query: vec![0.0; length],
                tag_mask: 0,
                config: config(true),
            },
        );
        let (_, result) = play(&graph, &mut instance, &context());
        assert!(
            matches!(
                result.diagnostics.as_slice(),
                [ClipSampleDiagnostic {
                    clip: None,
                    error: ClipSampleError::MotionQueryLength { database, expected, found },
                }] if *database == fixture.database_id && *expected == dimension && *found == length
            ),
            "{:?}",
            result.diagnostics
        );
        // A query in the database's layout replaces it and completes at the next boundary.
        assert_eq!(
            instance.runtime.pending_motion_queries[&0].query.len(),
            dimension
        );
        let (_, result) = play(&graph, &mut instance, &context());
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    }
}
