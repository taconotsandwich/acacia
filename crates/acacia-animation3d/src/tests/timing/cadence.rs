use super::motion_replay::motion_scene;
use super::*;
use crate::ragdoll::RagdollMapping;
use crate::skinning::compute_skinning_matrices;
use crate::tags::TagEventType;

mod changes;
mod streams;

/// The scene animator on the frame clock without root motion, at the manual
/// LOD `level` that picks its evaluation interval.
fn cadenced(ids: SceneIds, level: u8) -> (App, Entity) {
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
    animator.root_motion_mode = RootMotionMode::None;
    animator.lod_mode = AnimationLodMode::Manual;
    animator.lod_level = level;
    (app, entity)
}

fn set_intervals(app: &mut App, frame_intervals: &[u8]) {
    app.world
        .resource_mut::<AnimationEvaluationCadence>()
        .frame_intervals = frame_intervals.to_vec();
}

/// Count update frames without running them until `entity`'s next update
/// frame is due at `interval`.
fn align(app: &mut App, entity: Entity, interval: u8) {
    let time = app.world.resource_mut::<Time>();
    while !cadence_due(time.frame_count() + 1, entity, interval) {
        time.advance_seconds_before_schedule(0.0);
    }
}

/// A copy of `source`'s animator on the next entity, with outputs of its own.
fn spawn_twin(app: &mut App, source: Entity) -> Entity {
    let skeleton = app.world.get::<SkeletonRef>(source).unwrap().clone();
    let animator = app.world.get::<Animator3D>(source).unwrap().clone();
    let twin = app.world.spawn();
    app.world.insert(twin, skeleton);
    app.world.insert(twin, animator);
    app.world.insert(twin, PoseOutput::new(1));
    app.world.insert(twin, MorphWeights::new());
    app.world.insert(
        twin,
        SkinningData {
            matrices: Vec::new(),
        },
    );
    app.world.insert(twin, LocalTransform3D::default());
    twin
}

fn state(app: &App, entity: Entity) -> Vec<u8> {
    app.world
        .get::<Animator3D>(entity)
        .unwrap()
        .graph_instance
        .state
        .clone()
}

fn pose(app: &App, entity: Entity) -> Vec<BoneTransform> {
    app.world
        .get::<PoseOutput>(entity)
        .unwrap()
        .local_transforms
        .clone()
}

fn skinning(app: &App, entity: Entity) -> Vec<Mat4> {
    app.world
        .get::<SkinningData>(entity)
        .unwrap()
        .matrices
        .clone()
}

fn morphs(app: &App, entity: Entity) -> Vec<(String, f32)> {
    app.world
        .get::<MorphWeights>(entity)
        .unwrap()
        .weights
        .clone()
}

/// The pose the latest render frame drew for `entity`.
fn drawn(app: &App, entity: Entity) -> Vec<BoneTransform> {
    app.world
        .resource::<AnimationControllerOutputCache>()
        .controllers[&entity]
        .pose
        .clone()
}

/// A graph that holds the scene skeleton at rest.
fn rest_graph(ids: SceneIds) -> Handle<AnimationGraph> {
    loaded(AnimationGraph {
        skeleton_id: ids.skeleton,
        nodes: vec![
            GraphNode::RestPose { out: 0 },
            GraphNode::Output { input: 0 },
        ],
        parameter_layout: ParameterLayout::default(),
        clip_references: Vec::new(),
        max_concurrent_poses: 1,
        state_size: 0,
        state_metadata: Vec::new(),
    })
}

/// Run one frame; only a frame that updates advances the clock.
fn step(app: &mut App, dt: f32, execution: FrameExecution) {
    if matches!(execution, FrameExecution::RenderOnly) {
        app.schedule.run_frame(&mut app.world, execution);
    } else {
        tick(app, dt, execution);
    }
}

/// The tag events of the latest update frame.
fn frame_tags(app: &mut App) -> Vec<AnimationTagEvent> {
    app.world.swap_events();
    app.world
        .read_events::<AnimationTagEvent>()
        .map(|events| events.to_vec())
        .unwrap_or_default()
}

fn tags_of(events: &[AnimationTagEvent], entity: Entity) -> Vec<(String, TagEventType)> {
    events
        .iter()
        .filter(|event| event.entity == entity)
        .map(|event| (event.tag_name.clone(), event.event_type))
        .collect()
}

/// Update frames until the motion-matching node of `motion_scene` queries.
fn query_countdown(app: &App, entity: Entity) -> u16 {
    let state = state(app, entity);
    u16::from_le_bytes(state[14..16].try_into().unwrap())
}

/// Everything an animator leaves for simulation and drawing after a frame.
#[derive(Debug, PartialEq)]
struct Outputs {
    state: Vec<u8>,
    pose: Vec<BoneTransform>,
    skinning: Vec<Mat4>,
    morphs: Vec<(String, f32)>,
    root_motion: (Vec3, Quat),
    drawn_pose: Option<Vec<BoneTransform>>,
    drawn_skinning: Option<Vec<Mat4>>,
    drawn_morphs: Option<Vec<(String, f32)>>,
    tags: Vec<(String, TagEventType)>,
}

fn outputs(app: &App, entity: Entity, events: &[AnimationTagEvent]) -> Outputs {
    let root_motion = *app.world.get::<RootMotionDelta>(entity).unwrap();
    let cache = app.world.resource::<AnimationControllerOutputCache>();
    let snapshot = cache.controllers.get(&entity);
    Outputs {
        state: state(app, entity),
        pose: pose(app, entity),
        skinning: skinning(app, entity),
        morphs: morphs(app, entity),
        root_motion: (root_motion.translation, root_motion.rotation),
        drawn_pose: snapshot.map(|snapshot| snapshot.pose.clone()),
        drawn_skinning: snapshot.and_then(|snapshot| snapshot.skinning_matrices.clone()),
        drawn_morphs: snapshot
            .and_then(|snapshot| snapshot.morph_weights.as_ref())
            .map(|morphs| morphs.weights.clone()),
        tags: tags_of(events, entity),
    }
}

#[test]
fn an_interval_of_one_evaluates_and_draws_as_an_uncadenced_animator() {
    for (level, frame_intervals) in [(0, vec![1, 2, 4]), (2, vec![1])] {
        let ids = SceneIds::new();
        let (mut app, entity) = cadenced(ids, level);
        set_intervals(&mut app, &frame_intervals);
        // Script root motion keeps the twin off the cadence at every level.
        let twin = spawn_twin(&mut app, entity);
        app.world
            .get_component_mut::<Animator3D>(twin)
            .unwrap()
            .root_motion_mode = RootMotionMode::Script;
        let rest = rest_graph(ids);
        let frames = [
            (0.1, FrameExecution::UpdateAndRender),
            (0.05, FrameExecution::UpdateOnly),
            (0.0, FrameExecution::RenderOnly),
            (0.07, FrameExecution::UpdateAndRender),
            (0.06, FrameExecution::UpdateAndRender),
            (0.0, FrameExecution::RenderOnly),
            (0.09, FrameExecution::UpdateOnly),
            (0.11, FrameExecution::UpdateAndRender),
            (0.04, FrameExecution::UpdateAndRender),
            (0.08, FrameExecution::UpdateAndRender),
            (0.1, FrameExecution::UpdateAndRender),
            (0.1, FrameExecution::UpdateAndRender),
        ];
        for (frame, (dt, execution)) in frames.into_iter().enumerate() {
            for animated in [entity, twin] {
                let animator = app.world.get_component_mut::<Animator3D>(animated).unwrap();
                match frame {
                    4 => animator.speed = 1.5,
                    9 => animator.set_graph_handle(rest.clone()),
                    _ => {}
                }
            }
            step(&mut app, dt, execution);
            let events = frame_tags(&mut app);
            assert_eq!(
                outputs(&app, entity, &events),
                outputs(&app, twin, &events),
                "level {level} frame {frame}"
            );
        }
    }
}

#[test]
fn a_cadenced_animator_evaluates_skipped_time_late_and_draws_toward_it() {
    let ids = SceneIds::new();
    let (mut app, entity) = cadenced(ids, 1);
    align(&mut app, entity, 2);
    // Evaluates every update, ticked once per cadenced evaluation with the
    // time of the frames that evaluation covers.
    let (mut batched, batched_entity) = cadenced(ids, 1);
    set_intervals(&mut batched, &[1]);
    let (mut every, every_entity) = cadenced(ids, 1);
    set_intervals(&mut every, &[1]);
    let skeleton = app
        .world
        .get::<SkeletonRef>(entity)
        .unwrap()
        .skeleton
        .get()
        .unwrap();
    let mut owed = 0.0;
    let mut previous: Option<(Vec<BoneTransform>, f32)> = None;
    let mut tags = Vec::new();
    let dts = [0.1, 0.05, 0.12, 0.07, 0.09, 0.11, 0.06, 0.08, 0.13, 0.04];
    for (frame, dt) in dts.into_iter().enumerate() {
        let (state_before, pose_before) = (state(&app, entity), pose(&app, entity));
        tick(&mut app, dt, FrameExecution::UpdateAndRender);
        let tags_now = tags_of(&frame_tags(&mut app), entity);
        tick(&mut every, dt, FrameExecution::UpdateOnly);
        let (drawn_pose, drawn_shape, drawn_skinning) = {
            let cache = app.world.resource::<AnimationControllerOutputCache>();
            let snapshot = &cache.controllers[&entity];
            (
                snapshot.pose.clone(),
                snapshot.morph_weights.as_ref().unwrap().weights[0].1,
                snapshot.skinning_matrices.clone().unwrap(),
            )
        };
        if frame % 2 == 1 {
            owed += dt;
            assert_eq!(state(&app, entity), state_before, "frame {frame}");
            assert_eq!(pose(&app, entity), pose_before, "frame {frame}");
            assert!(tags_now.is_empty(), "frame {frame}: {tags_now:?}");
            assert_eq!(drawn_pose, pose(&app, entity), "frame {frame}");
            assert_eq!(drawn_skinning, skinning(&app, entity), "frame {frame}");
        } else {
            tick(&mut batched, owed + dt, FrameExecution::UpdateOnly);
            owed = 0.0;
            let batched_tags = tags_of(&frame_tags(&mut batched), batched_entity);
            assert_eq!(state(&app, entity), state(&batched, batched_entity));
            assert_eq!(pose(&app, entity), pose(&batched, batched_entity));
            assert_eq!(skinning(&app, entity), skinning(&batched, batched_entity));
            assert_eq!(morphs(&app, entity), morphs(&batched, batched_entity));
            assert_eq!(tags_now, batched_tags, "frame {frame}");
            close(cursor(&app, entity), cursor(&every, every_entity));
            close(
                pose(&app, entity)[0].translation.x,
                pose(&every, every_entity)[0].translation.x,
            );
            // Half an interval on from the pose drawn the frame before.
            let now = pose(&app, entity);
            let shape = morphs(&app, entity)[0].1;
            let (from, from_shape) = previous.clone().unwrap_or((now.clone(), shape));
            let expected: Vec<_> = from
                .iter()
                .zip(&now)
                .map(|(from, now)| blend_bone(from, now, 0.5))
                .collect();
            assert_eq!(drawn_pose, expected, "frame {frame}");
            assert_eq!(drawn_shape, from_shape + (shape - from_shape) * 0.5);
            assert_eq!(
                drawn_skinning,
                compute_skinning_matrices(&skeleton, &drawn_pose)
            );
        }
        tags.extend(tags_now.into_iter().map(|(name, kind)| (frame, name, kind)));
        previous = Some((drawn_pose, drawn_shape));
    }
    assert_eq!(
        tags,
        [
            (2, "active".to_string(), TagEventType::Enter),
            (8, "active".to_string(), TagEventType::Exit),
        ]
    );
}

#[test]
fn a_crowd_at_one_level_spreads_its_evaluations_over_the_interval() {
    for (level, count, interval) in [(1, 2, 2), (2, 8, 4)] {
        let (mut app, first) = cadenced(SceneIds::new(), level);
        let mut crowd = vec![first];
        for _ in 1..count {
            crowd.push(spawn_twin(&mut app, first));
        }
        assert!(
            crowd
                .windows(2)
                .all(|pair| pair[1].index() == pair[0].index() + 1)
        );
        // A new animator evaluates at once, whatever its phase.
        tick(&mut app, 0.05, FrameExecution::UpdateOnly);
        let mut cursors: Vec<f32> = crowd
            .iter()
            .map(|&animated| cursor(&app, animated))
            .collect();
        let mut evaluations = vec![Vec::new(); count];
        for frame in 1..=8 {
            tick(&mut app, 0.05, FrameExecution::UpdateOnly);
            let now: Vec<f32> = crowd
                .iter()
                .map(|&animated| cursor(&app, animated))
                .collect();
            let evaluated: Vec<usize> = (0..count)
                .filter(|&index| now[index].to_bits() != cursors[index].to_bits())
                .collect();
            assert_eq!(
                evaluated.len(),
                count / interval,
                "level {level} frame {frame}"
            );
            for &index in &evaluated {
                close(now[index], 0.05 * (frame + 1) as f32);
                evaluations[index].push(frame);
            }
            cursors = now;
        }
        for frames in &evaluations {
            assert_eq!(frames.len(), 8 / interval, "level {level}: {frames:?}");
            assert!(
                frames.windows(2).all(|pair| pair[1] - pair[0] == interval),
                "level {level}: {frames:?}"
            );
        }
    }
}

#[derive(Debug, Clone, Copy)]
enum Coupling {
    FixedClock,
    TransformRootMotion,
    ScriptRootMotion,
    Ragdoll,
}

#[test]
fn fixed_root_motion_and_ragdoll_animators_evaluate_every_tick() {
    let couplings = [
        Coupling::FixedClock,
        Coupling::TransformRootMotion,
        Coupling::ScriptRootMotion,
        Coupling::Ragdoll,
    ];
    for level in [0, 2] {
        for coupling in couplings {
            let (mut app, entity) = match coupling {
                Coupling::FixedClock => {
                    let (mut app, entity) = scene_with(AnimationUpdateMode::Fixed, SceneIds::new());
                    app.world.resource_mut::<FixedTimestep>().fixed_delta_secs = 0.125;
                    (app, entity)
                }
                _ => scene_with(AnimationUpdateMode::Frame, SceneIds::new()),
            };
            set_intervals(&mut app, &[4]);
            let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
            animator.lod_mode = AnimationLodMode::Manual;
            animator.lod_level = level;
            animator.root_motion_mode = match coupling {
                Coupling::TransformRootMotion => RootMotionMode::Transform,
                Coupling::ScriptRootMotion => RootMotionMode::Script,
                Coupling::FixedClock | Coupling::Ragdoll => RootMotionMode::None,
            };
            if matches!(coupling, Coupling::Ragdoll) {
                app.world.insert(entity, RagdollMapping::default());
            }
            for frame in 1..=7 {
                tick(&mut app, 0.125, FrameExecution::UpdateOnly);
                assert_eq!(
                    cursor(&app, entity),
                    0.125 * frame as f32,
                    "{coupling:?} level {level} frame {frame}"
                );
            }
        }
    }
}

#[test]
fn a_cadenced_motion_match_counts_skipped_frames_toward_its_next_query() {
    for (level, expected) in [
        (0, [3, 2, 1, 0, 3, 2, 1, 0, 3, 2, 1, 0, 3]),
        // Every third frame: the query waits for the first evaluation at
        // least four frames after the one before.
        (1, [3, 3, 3, 0, 0, 0, 3, 3, 3, 0, 0, 0, 3]),
    ] {
        let (mut app, entity, _) = motion_scene();
        let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
        animator.update_mode = AnimationUpdateMode::Frame;
        animator.root_motion_mode = RootMotionMode::None;
        animator.lod_mode = AnimationLodMode::Manual;
        animator.lod_level = level;
        *app.world.resource_mut::<MotionMatchLodConfig>() = MotionMatchLodConfig {
            lod0_query_rate: 4,
            lod1_query_rate: 4,
            lod2_fallback: true,
        };
        set_intervals(&mut app, &[1, 3]);
        align(&mut app, entity, 3);
        let countdowns: Vec<u16> = (0..expected.len())
            .map(|_| {
                tick(&mut app, 0.1, FrameExecution::UpdateOnly);
                query_countdown(&app, entity)
            })
            .collect();
        assert_eq!(countdowns, expected, "level {level}");
    }
}

#[test]
fn a_cadenced_animator_reports_every_crossed_tag_in_order() {
    let ids = SceneIds::new();
    let (mut app, entity) = cadenced(ids, 2);
    let clip = app
        .world
        .resource::<AssetServer>()
        .get_handle::<AnimationClip3D>(ids.clip)
        .unwrap();
    let mut points = clip.get().unwrap().as_ref().clone();
    points.tags = (0..10)
        .map(|index| {
            let time = 0.05 + 0.1 * index as f32;
            AnimationTag {
                name: format!("t{index}"),
                start_time: time,
                end_time: time,
                payload: TagPayload::None,
            }
        })
        .collect();
    assert!(clip.reload_with(points));
    let twin = spawn_twin(&mut app, entity);
    app.world
        .get_component_mut::<Animator3D>(twin)
        .unwrap()
        .lod_level = 0;
    align(&mut app, entity, 4);
    let (mut cadenced_tags, mut twin_tags) = (Vec::new(), Vec::new());
    let (mut cadenced_counts, mut twin_counts) = (Vec::new(), Vec::new());
    for _ in 0..9 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
        let events = frame_tags(&mut app);
        let (skipping, every) = (tags_of(&events, entity), tags_of(&events, twin));
        cadenced_counts.push(skipping.len());
        twin_counts.push(every.len());
        cadenced_tags.extend(skipping);
        twin_tags.extend(every);
    }
    assert_eq!(cadenced_counts, [2, 0, 0, 0, 8, 0, 0, 0, 8]);
    assert_eq!(twin_counts, [2; 9]);
    assert_eq!(cadenced_tags, twin_tags);
}
