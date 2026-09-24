//! An animator with [`AnimatorDebug3D`] records what each evaluation read,
//! ran and sampled, and simulates exactly as one without it.

use super::streaming::{tag_events, visible};
use super::*;
use crate::debug::{AnimatorDebug3D, AnimatorDebugSnapshot, MotionMatchDebug};
use crate::graph::descriptor::*;
use crate::graph::node::DEFAULT_STEERING_HALF_LIFE;
use crate::graph::parameter::AnimationParameters;
use crate::motion_matching::database::MotionDatabase;
use crate::motion_matching::features::{FeatureWeights, MotionFeatureSchema};

/// Replace the scene's animator with one playing `graph`, loaded as the
/// scene's graph asset.
fn play(app: &mut App, entity: Entity, ids: SceneIds, graph: AnimationGraph) {
    let mut animator = Animator3D::from_graph_handle(loaded_as(ids.graph, graph));
    animator.root_motion_mode = RootMotionMode::Transform;
    app.world.insert(entity, animator);
}

/// The snapshot of the animator's latest evaluation.
fn recorded(app: &App, entity: Entity) -> AnimatorDebugSnapshot {
    app.world
        .get::<AnimatorDebug3D>(entity)
        .unwrap()
        .snapshot()
        .cloned()
        .expect("a recorded snapshot")
}

fn state_bytes(app: &App, entity: Entity) -> Vec<u8> {
    AnimationSnapshot::capture(&app.world, entity)
        .unwrap()
        .to_bytes()
        .unwrap()
}

fn restore(app: &mut App, bytes: &[u8]) {
    let mut snapshot = AnimationSnapshot::from_bytes(bytes).unwrap();
    snapshot.restore(&mut app.world).unwrap();
}

fn raise(app: &mut App, entity: Entity, flag: &str) {
    let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
    let layout = animator.parameter_layout.clone();
    assert!(animator.set_bool(&layout, flag, true));
}

/// A frame-clock scene blending the scene clip into a copy of it, loaded as
/// the returned id, by the float `mix`. The copy plays at the float `speed`.
/// The graph also declares the trigger `fire`, which no node reads.
fn blend_scene() -> (App, Entity, SceneIds, AssetId) {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let other = AssetId::new();
    let server = app.world.resource_mut::<AssetServer>();
    let source = server.get_handle::<AnimationClip3D>(ids.clip).unwrap();
    crate::test_assets::load(server, other, source.get().unwrap().as_ref());
    let parameter_layout = ParameterLayout {
        float_names: HashMap::from([("mix".into(), 0), ("speed".into(), 1)]),
        trigger_names: HashMap::from([("fire".into(), 0)]),
        float_defaults: vec![0.25, 2.0],
        ..ParameterLayout::default()
    };
    let graph = AnimationGraph {
        skeleton_id: ids.skeleton,
        nodes: vec![
            GraphNode::SampleClip {
                clip: ids.clip.into(),
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            },
            GraphNode::SampleClip {
                clip: other.into(),
                cursor_offset: 4,
                speed_param: Some(1),
                out: 1,
            },
            GraphNode::Blend {
                a: 0,
                b: 1,
                alpha_param: 0,
                out: 2,
            },
            GraphNode::Output { input: 2 },
        ],
        parameter_layout,
        clip_references: vec![ids.clip, other],
        max_concurrent_poses: 3,
        state_size: 8,
        state_metadata: Vec::new(),
    };
    play(&mut app, entity, ids, graph);
    app.world.insert(entity, AnimatorDebug3D::default());
    (app, entity, ids, other)
}

/// The cursors of the blend scene's two samplers.
fn cursors(app: &App, entity: Entity) -> [f32; 2] {
    let animator = app.world.get::<Animator3D>(entity).unwrap();
    let state = &animator.graph_instance.state;
    [0, 4].map(|at| f32::from_le_bytes(state[at..at + 4].try_into().unwrap()))
}

#[test]
fn a_trigger_is_recorded_as_the_evaluation_read_it() {
    let (mut app, entity, ids, _) = blend_scene();
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    assert!(!recorded(&app, entity).parameters.trigger(0));
    let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
    let layout = animator.parameter_layout.clone();
    assert!(animator.set_trigger(&layout, "fire"));
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    let record = recorded(&app, entity);
    assert!(record.parameters.trigger(0));
    // The evaluation reset it after reading it.
    let animator = app.world.get::<Animator3D>(entity).unwrap();
    assert!(!animator.parameters.trigger(0));
    let floats = |parameters: &AnimationParameters| (parameters.float(0), parameters.float(1));
    assert_eq!(floats(&record.parameters), (0.25, 2.0));
    assert_eq!(floats(&animator.parameters), (0.25, 2.0));
    assert_eq!(record.graph, ids.graph);
}

#[test]
fn a_blend_records_both_clips_with_their_cursors_and_weights() {
    let (mut app, entity, ids, other) = blend_scene();
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    let before = cursors(&app, entity);
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    let after = cursors(&app, entity);
    // The copy plays at twice the speed.
    close(after[1] - before[1], 2.0 * (after[0] - before[0]));
    let range = |clip_id, index: usize, weight| SampledClipRange {
        clip_id,
        previous_cursor: before[index],
        cursor: after[index],
        weight,
    };
    assert_eq!(
        recorded(&app, entity).clips,
        [range(ids.clip, 0, 0.75), range(other, 1, 0.25)]
    );
}

/// Tick the motion scene and return its node's entry.
fn step(app: &mut App, entity: Entity) -> MotionMatchDebug {
    tick(app, 0.1, FrameExecution::UpdateOnly);
    let mut entries = recorded(app, entity).motion_matches;
    assert_eq!(entries.len(), 1);
    entries.remove(0)
}

/// The clip and cursor the motion scene's node stored.
fn stored(app: &App, entity: Entity) -> (u16, f32) {
    let animator = app.world.get::<Animator3D>(entity).unwrap();
    let state = &animator.graph_instance.state;
    (
        u16::from_le_bytes(state[0..2].try_into().unwrap()),
        f32::from_le_bytes(state[2..6].try_into().unwrap()),
    )
}

#[test]
fn a_restore_forgets_the_motion_queries_of_the_timeline_it_leaves() {
    let (mut app, entity, _) = super::motion_replay::motion_scene();
    app.world.insert(entity, AnimatorDebug3D::default());
    // The first tick requests a query, and the fourth consumes it.
    assert_eq!(step(&mut app, entity).query, None);
    let request = app
        .world
        .get::<Animator3D>(entity)
        .unwrap()
        .graph_instance
        .runtime
        .pending_motion_queries[&0]
        .query
        .clone();
    let saved = state_bytes(&app, entity);
    for _ in 0..2 {
        assert_eq!(step(&mut app, entity).query, None);
    }
    let consumed = step(&mut app, entity);
    let query = consumed.query.clone().expect("a consumed query");
    assert_eq!(
        (query.features, query.accepted, query.seconds_since_query),
        (request, true, 0.0)
    );
    let aged = step(&mut app, entity).query.expect("the consumed query");
    close(aged.seconds_since_query, 0.1);

    restore(&mut app, &saved);
    let first = step(&mut app, entity);
    assert_eq!(first.query, None);
    assert_eq!((first.clip_index, first.cursor), stored(&app, entity));
    assert_eq!(step(&mut app, entity).query, None);
    // The restored request is consumed again, into the same record.
    assert_eq!(step(&mut app, entity), consumed);
}

#[test]
fn another_graph_forgets_the_motion_queries_of_the_previous_one() {
    let (mut app, entity, _) = super::motion_replay::motion_scene();
    app.world.insert(entity, AnimatorDebug3D::default());
    for _ in 0..3 {
        step(&mut app, entity);
    }
    assert!(step(&mut app, entity).query.is_some());
    let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
    let graph = animator
        .graph_instance
        .graph
        .get()
        .unwrap()
        .as_ref()
        .clone();
    animator.set_graph_handle(loaded(graph));
    // The same node over the same database starts over in the new graph.
    assert_eq!(step(&mut app, entity).query, None);
}

#[test]
fn a_settled_animator_records_its_parameters_without_evaluating() {
    let ids = SceneIds::new();
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let graph = compile_descriptor(&AnimationGraphDescriptor {
        skeleton_id: ids.skeleton,
        parameters: vec![AnimationParameterDescriptor {
            id: AnimationParameterId(1),
            name: "weight".into(),
            default_value: AnimationParameterDefault::Float(0.5),
        }],
        slots: Vec::new(),
        nodes: vec![AnimationNodeDescriptor::RestPose {
            id: AnimationNodeId(1),
        }],
        output: AnimationNodeId(1),
    })
    .unwrap();
    play(&mut app, entity, ids, graph);
    app.world.insert(entity, GlobalTransform3D::identity());
    for _ in 0..3 {
        tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    }
    let settled = |app: &App| {
        let cache = app.world.resource::<AnimationEvaluationCache>();
        let scratch = &cache.entries[&entity];
        scratch.has_evaluated && scratch.settled
    };
    // Each evaluation keeps the entity transform it read.
    let read_global = |app: &App| {
        let animator = app.world.get::<Animator3D>(entity).unwrap();
        animator.graph_instance.runtime.previous_entity_global
    };
    let held = |app: &App| {
        let animator = app.world.get::<Animator3D>(entity).unwrap();
        let state = animator.capture_state().unwrap().to_bytes().unwrap();
        (state, visible(app, entity))
    };
    assert!(settled(&app));
    let identity = global_transform_to_mat4(GlobalTransform3D::identity());
    assert_eq!(read_global(&app), Some(identity));
    let before = held(&app);

    // An evaluation would read the moved transform, which propagation keeps.
    let moved = LocalTransform3D {
        position: Vec3::new(3.0, 0.0, 0.0),
        ..LocalTransform3D::default()
    };
    app.world.insert(entity, moved);
    app.world.insert(entity, AnimatorDebug3D::default());
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    assert!(settled(&app));
    assert_eq!(read_global(&app), Some(identity));
    assert!(held(&app) == before);
    let record = recorded(&app, entity);
    assert_eq!(record.graph, ids.graph);
    let parameters = format!(
        "{:?}",
        app.world.get::<Animator3D>(entity).unwrap().parameters
    );
    assert_eq!(format!("{:?}", record.parameters), parameters);
    assert!(record.state_machines.is_empty());
    assert!(record.clips.is_empty());
    assert!(record.motion_matches.is_empty());

    // A parameter change is evaluated, and reads the moved transform.
    let animator = app.world.get_component_mut::<Animator3D>(entity).unwrap();
    let layout = animator.parameter_layout.clone();
    assert!(animator.set_float(&layout, "weight", 0.75));
    tick(&mut app, 0.1, FrameExecution::UpdateOnly);
    let moved = global_transform_to_mat4(moved.to_global());
    assert_eq!(read_global(&app), Some(moved));
    assert_eq!(recorded(&app, entity).parameters.float(0), 0.75);
}

/// A frame-clock scene whose graph blends a state machine with a synchronous
/// and an asynchronous motion match node, each querying every other tick. In
/// the machine `go` blends from `a` to `b`, and `stop` interrupts any state or
/// transition into `c`, whose clip, loaded as `late`, has only a `late` tag.
/// The motion database is loaded as `database`.
fn replay_scene(ids: SceneIds, late: AssetId, database: AssetId, debug: bool) -> (App, Entity) {
    let (mut app, entity) = scene_with(AnimationUpdateMode::Frame, ids);
    let skeleton = app
        .world
        .get::<SkeletonRef>(entity)
        .unwrap()
        .skeleton
        .get()
        .unwrap();
    let server = app.world.resource_mut::<AssetServer>();
    let source = server.get_handle::<AnimationClip3D>(ids.clip).unwrap();
    let mut clip = source.get().unwrap().as_ref().clone();
    clip.tags = vec![AnimationTag {
        name: "late".into(),
        start_time: 0.25,
        end_time: 0.45,
        payload: TagPayload::None,
    }];
    crate::test_assets::load(server, late, &clip);
    let schema = MotionFeatureSchema::new(
        ids.skeleton,
        &skeleton,
        vec![0],
        vec![0.5],
        FeatureWeights::default(),
    )
    .unwrap();
    let dimension = schema.dimension();
    let mut frames = MotionDatabase::new(schema, 30.0);
    frames.clips = vec![ids.clip.into()];
    frames.features = [vec![0.0; dimension], vec![0.5; dimension]].concat();
    frames.clip_indices = vec![0, 0];
    frames.clip_times = vec![0.25, 0.75];
    frames.tags = vec![0, 0];
    frames.frame_count = 2;
    crate::test_assets::load(server, database, &frames);

    let id = AnimationNodeId;
    let parameter = |parameter, name: &str, default_value| AnimationParameterDescriptor {
        id: AnimationParameterId(parameter),
        name: name.into(),
        default_value,
    };
    let clip = |node, clip: AssetId| AnimationNodeDescriptor::Clip {
        id: id(node),
        clip: clip.into(),
        speed_parameter: None,
    };
    let state = |name: &str, node| AnimationStateDescriptor {
        name: name.into(),
        pose: id(node),
        tags: Vec::new(),
    };
    let transition =
        |source, target: &str, parameter, duration, priority| AnimationTransitionDescriptor {
            source,
            target: target.into(),
            condition: AnimationConditionDescriptor::Bool {
                parameter: AnimationParameterId(parameter),
                expected: true,
            },
            duration,
            priority,
            interruptible: true,
        };
    let motion_match = |node, async_queries| AnimationNodeDescriptor::MotionMatch {
        id: id(node),
        database_id: database,
        config: AnimationMotionMatchDescriptor {
            pose_weight: 1.0,
            trajectory_weight: 1.0,
            query_rate: 2,
            inertialize_duration: 0.2,
            change_threshold: 0.0,
            async_queries,
            desired_velocity_parameter: None,
            desired_facing_parameter: None,
            steering_half_life: DEFAULT_STEERING_HALF_LIFE,
        },
    };
    let blend = |node, a, b| AnimationNodeDescriptor::Blend {
        id: id(node),
        a: id(a),
        b: id(b),
        alpha_parameter: AnimationParameterId(3),
    };
    let graph = compile_descriptor(&AnimationGraphDescriptor {
        skeleton_id: ids.skeleton,
        parameters: vec![
            parameter(1, "go", AnimationParameterDefault::Bool(false)),
            parameter(2, "stop", AnimationParameterDefault::Bool(false)),
            parameter(3, "mix", AnimationParameterDefault::Float(0.5)),
        ],
        slots: Vec::new(),
        nodes: vec![
            clip(1, ids.clip),
            clip(2, ids.clip),
            clip(3, late),
            AnimationNodeDescriptor::StateMachine {
                id: id(4),
                states: vec![state("a", 1), state("b", 2), state("c", 3)],
                transitions: vec![
                    transition(
                        AnimationTransitionSourceDescriptor::State("a".into()),
                        "b",
                        1,
                        0.5,
                        0,
                    ),
                    transition(AnimationTransitionSourceDescriptor::Any, "c", 2, 0.4, 1),
                ],
            },
            motion_match(5, false),
            motion_match(6, true),
            blend(7, 5, 6),
            blend(8, 4, 7),
        ],
        output: id(8),
    })
    .unwrap();
    play(&mut app, entity, ids, graph);
    app.world
        .resource_mut::<MotionMatchLodConfig>()
        .lod0_query_rate = 2;
    if debug {
        app.world.insert(entity, AnimatorDebug3D::default());
    }
    (app, entity)
}

/// Tick both runs, check that they simulated the same, and return what the
/// second, recorded run recorded and the tag events of the tick.
fn tick_both(runs: &mut [(App, Entity); 2], index: usize) -> (AnimatorDebugSnapshot, Vec<String>) {
    for (app, _) in runs.iter_mut() {
        tick(app, 0.1, FrameExecution::UpdateOnly);
    }
    let [(off, a), (on, b)] = runs;
    assert!(state_bytes(off, *a) == state_bytes(on, *b), "tick {index}");
    assert_eq!(visible(off, *a), visible(on, *b), "tick {index}");
    let tags = tag_events(on);
    assert_eq!(tag_events(off), tags, "tick {index}");
    (recorded(on, *b), tags)
}

#[test]
fn a_recorded_animator_simulates_as_an_unrecorded_one_across_a_restore() {
    let ids = SceneIds::new();
    let (late, database) = (AssetId::new(), AssetId::new());
    let mut runs = [false, true].map(|debug| replay_scene(ids, late, database, debug));
    let (mut records, mut tags) = (Vec::new(), Vec::new());
    let mut ticks = |runs: &mut [(App, Entity); 2], count: usize| {
        for _ in 0..count {
            let (record, tick_tags) = tick_both(runs, records.len());
            records.push(record);
            tags.extend(tick_tags);
        }
    };
    ticks(&mut runs, 2);
    for (app, entity) in &mut runs {
        raise(app, *entity, "go");
    }
    ticks(&mut runs, 2);
    for (app, entity) in &mut runs {
        raise(app, *entity, "stop");
    }
    // Saved inside the interruption, with an asynchronous query pending.
    ticks(&mut runs, 2);
    {
        let (app, entity) = &runs[1];
        let animator = app.world.get::<Animator3D>(*entity).unwrap();
        let runtime = &animator.graph_instance.runtime;
        assert!(!runtime.state_machine_transition_poses.is_empty());
        assert!(!runtime.pending_motion_queries.is_empty());
    }
    let saved = runs
        .each_ref()
        .map(|(app, entity)| state_bytes(app, *entity));
    ticks(&mut runs, 4);
    for ((app, _), bytes) in runs.iter_mut().zip(&saved) {
        restore(app, bytes);
    }
    ticks(&mut runs, 6);

    let frozen: Vec<bool> = records
        .iter()
        .flat_map(|record| &record.state_machines)
        .filter_map(|machine| machine.transition.as_ref())
        .map(|transition| transition.frozen)
        .collect();
    assert!(
        frozen.contains(&false) && frozen.contains(&true),
        "{frozen:?}"
    );
    assert!(records.iter().any(|record| {
        let entries = &record.motion_matches;
        entries.len() == 2 && entries.iter().all(|entry| entry.query.is_some())
    }));
    for tag in ["\"active\"", "\"late\""] {
        assert!(tags.iter().any(|event| event.contains(tag)), "{tags:?}");
    }
}
