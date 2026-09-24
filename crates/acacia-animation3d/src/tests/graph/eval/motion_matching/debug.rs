//! A recorded evaluation reports each MotionMatch node that ran, with the
//! latest query boundary that consumed a result.

use super::*;
use crate::debug::{AnimatorDebug3D, MotionMatchDebug, MotionQueryDebug};
use crate::graph::descriptor::{
    AnimationConditionDescriptor, AnimationGraphDescriptor, AnimationMotionMatchDescriptor,
    AnimationNodeDescriptor, AnimationNodeId, AnimationParameterDefault,
    AnimationParameterDescriptor, AnimationParameterId, AnimationStateDescriptor,
    AnimationTransitionDescriptor, AnimationTransitionSourceDescriptor, compile_descriptor,
};

/// Evaluate `nodes` once as [`play`] does, recording into `debug`.
fn record(
    nodes: &[GraphNode],
    instance: &mut GraphInstance,
    params: &AnimationParameters,
    context: &EvalContext,
    debug: &mut AnimatorDebug3D,
) {
    let mut arena = PoseArena::new(8, context.skeleton.bone_count);
    let result =
        evaluate_recorded_with_instance(nodes, instance, params, &mut arena, context, Some(debug));
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
}

fn entries(debug: &AnimatorDebug3D) -> &[MotionMatchDebug] {
    &debug.snapshot().expect("snapshot").motion_matches
}

/// The clip and cursor the node at `state_offset` stored.
fn stored(instance: &GraphInstance, state_offset: u32) -> (u16, f32) {
    (
        read_u16(&instance.state, state_offset + MOTION_MATCH_CLIP_OFFSET),
        read_f32(&instance.state, state_offset + MOTION_MATCH_CURSOR_OFFSET),
    )
}

fn no_parameters() -> AnimationParameters {
    AnimationParameters::new(&ParameterLayout::default())
}

/// Checks `query`'s candidates against `db`: the `count` lowest-cost frames
/// on the recorded features, lowest first, the first the frame
/// `query_database` picks, each cost the frame's and the sum of its group
/// costs.
fn check_candidates(
    db: &MotionDatabase,
    query: &MotionQueryDebug,
    config: &MotionMatchConfig,
    count: usize,
) {
    let candidates = &query.candidates;
    assert_eq!(candidates.len(), count);
    assert!(
        candidates
            .windows(2)
            .all(|pair| pair[0].cost <= pair[1].cost)
    );
    let best = query_database(db, &query.features, 0, config).unwrap();
    let first = &candidates[0];
    assert_eq!(
        (
            first.frame,
            first.clip_index,
            first.time,
            first.cost.to_bits()
        ),
        (best.frame, best.clip_index, best.time, best.cost.to_bits())
    );
    for candidate in candidates {
        assert_eq!(
            (candidate.clip_index, candidate.time),
            (
                db.clip_indices[candidate.frame],
                db.clip_times[candidate.frame]
            )
        );
        let cost = frame_cost(db, candidate.frame, &query.features, config);
        assert_eq!(cost.map(f32::to_bits), Some(candidate.cost.to_bits()));
        let sum: f32 = candidate.group_costs.iter().sum();
        assert_eq!(sum.to_bits(), candidate.cost.to_bits());
    }
    let last = candidates[count - 1].cost;
    for frame in 0..db.frame_count as usize {
        if candidates.iter().all(|candidate| candidate.frame != frame) {
            assert!(frame_cost(db, frame, &query.features, config).unwrap() >= last);
        }
    }
}

/// One MotionMatch node over `database` with `config`, and the output.
fn motion_match(database: AssetId, config: &MotionMatchConfig) -> [GraphNode; 2] {
    [
        GraphNode::MotionMatch {
            db_id: database,
            config: config.clone(),
            state_offset: 0,
            out: 0,
        },
        GraphNode::Output { input: 0 },
    ]
}

#[test]
fn a_synchronous_query_is_recorded_at_its_boundary_and_ages_until_the_next() {
    let fixture = fixture();
    let db = &fixture.database;
    let time = db.clip_times[nearest_frame(db, WALK, 1.0).unwrap()];
    let history = fixture.history(WALK, time, Mat4::IDENTITY);
    let config = MotionMatchConfig {
        query_rate: 3,
        ..config(false)
    };
    let graph = motion_match(fixture.database_id, &config);
    let context = |delta_time| EvalContext {
        delta_time,
        ..fixture.context(&fixture.skeleton, history.global)
    };
    let params = no_parameters();
    let mut instance = history.instance();
    let mut debug = AnimatorDebug3D::default();
    debug.candidate_count = 3;

    record(
        &graph,
        &mut instance,
        &params,
        &context(1.0 / SAMPLE_RATE),
        &mut debug,
    );
    let entry = entries(&debug)[0].clone();
    assert_eq!((entry.node, entry.database), (0, fixture.database_id));
    assert_eq!((entry.clip_index, entry.cursor), stored(&instance, 0));
    let queried = entry.query.unwrap();
    assert_eq!(queried.features, fixture.query(&history));
    assert!(queried.accepted);
    assert_eq!(queried.seconds_since_query, 0.0);
    check_candidates(db, &queried, &config, 3);

    // The two evaluations before the next boundary carry the record on.
    let mut seconds = 0.0;
    for delta_time in [0.03, 0.07] {
        record(
            &graph,
            &mut instance,
            &params,
            &context(delta_time),
            &mut debug,
        );
        seconds += delta_time;
        let entry = &entries(&debug)[0];
        assert_eq!((entry.clip_index, entry.cursor), stored(&instance, 0));
        let query = entry.query.as_ref().unwrap();
        assert_eq!(query.seconds_since_query, seconds);
        assert_eq!(
            (&query.features, &query.candidates),
            (&queried.features, &queried.candidates)
        );
    }
    record(
        &graph,
        &mut instance,
        &params,
        &context(1.0 / SAMPLE_RATE),
        &mut debug,
    );
    let query = entries(&debug)[0].query.as_ref().unwrap();
    assert_eq!(query.seconds_since_query, 0.0);
    assert_ne!(query.features, queried.features);
    check_candidates(db, query, &config, 3);
}

#[test]
fn an_asynchronous_query_records_the_query_its_request_carried() {
    let fixture = fixture();
    let db = &fixture.database;
    let time = db.clip_times[nearest_frame(db, WALK, 1.0).unwrap()];
    let history = fixture.history(WALK, time, Mat4::IDENTITY);
    let queries = MotionMatchAsyncQueries::default();
    let context = EvalContext {
        motion_match_async_queries: Some(&queries),
        ..fixture.context(&fixture.skeleton, history.global)
    };
    let graph = nodes(fixture.database_id, true);
    let params = no_parameters();
    let mut instance = history.instance();
    let mut debug = AnimatorDebug3D::default();

    // The first boundary only requests a result.
    record(&graph, &mut instance, &params, &context, &mut debug);
    let entry = &entries(&debug)[0];
    assert_eq!(entry.query, None);
    assert_eq!((entry.clip_index, entry.cursor), stored(&instance, 0));
    let requested = instance.runtime.pending_motion_queries[&0].query.clone();
    assert_eq!(requested, fixture.query(&history));

    record(&graph, &mut instance, &params, &context, &mut debug);
    let query = entries(&debug)[0].query.as_ref().unwrap();
    assert_eq!(query.features, requested);
    assert_ne!(
        query.features,
        instance.runtime.pending_motion_queries[&0].query
    );
    assert_eq!(query.seconds_since_query, 0.0);
    check_candidates(db, query, &config(true), 8);
}

/// Evaluate an async node at a query boundary, playing `clip` at `time` after
/// `history`, with `pending` the query requested at the previous boundary.
/// Returns the node's entry and what it stored.
fn record_at_boundary(
    fixture: &Fixture,
    history: &History,
    (clip, time): (u16, f32),
    pending: Vec<f32>,
    change_threshold: f32,
) -> (MotionMatchDebug, (u16, f32)) {
    let config = MotionMatchConfig {
        change_threshold,
        ..config(true)
    };
    let mut instance = history.instance();
    write_u16(&mut instance.state, MOTION_MATCH_CLIP_OFFSET, clip);
    write_f32(&mut instance.state, MOTION_MATCH_CURSOR_OFFSET, time);
    instance.runtime.pending_motion_queries.insert(
        0,
        MotionMatchRequest {
            database_id: fixture.database_id,
            query: pending,
            tag_mask: 0,
            config: config.clone(),
        },
    );
    let queries = MotionMatchAsyncQueries::default();
    let context = EvalContext {
        motion_match_async_queries: Some(&queries),
        ..fixture.context(&fixture.skeleton, history.global)
    };
    let graph = motion_match(fixture.database_id, &config);
    let mut debug = AnimatorDebug3D::default();
    record(
        &graph,
        &mut instance,
        &no_parameters(),
        &context,
        &mut debug,
    );
    (entries(&debug)[0].clone(), stored(&instance, 0))
}

#[test]
fn consumed_results_record_whether_the_node_accepted_them() {
    let fixture = fixture();
    let db = &fixture.database;
    let config = config(true);
    let walk = nearest_frame(db, WALK, 1.0).unwrap();
    let time = db.clip_times[walk];
    let strafe = nearest_frame(db, STRAFE, time).unwrap();
    let history = fixture.history(WALK, time, Mat4::IDENTITY);
    let query = fixture.query(&history);
    let cost = |frame| frame_cost(db, frame, &query, &config).unwrap();
    let mirrored: Vec<f32> = db
        .frame(walk)
        .unwrap()
        .iter()
        .zip(db.frame(strafe).unwrap())
        .map(|(walk, strafe)| 2.0 * walk - strafe)
        .collect();
    let cases = [
        // STRAFE answers the previous query, but WALK matches the current one.
        (
            (WALK, time),
            db.frame(strafe).unwrap().to_vec(),
            0.0,
            STRAFE,
            false,
        ),
        // WALK answers it and beats the STRAFE frame played by the threshold.
        (
            (STRAFE, time),
            mirrored,
            (cost(strafe) - cost(walk)) / 2.0,
            WALK,
            true,
        ),
    ];
    for (playing, pending, threshold, result, accepted) in cases {
        let (entry, kept) =
            record_at_boundary(&fixture, &history, playing, pending.clone(), threshold);
        assert_eq!((entry.clip_index, entry.cursor), kept);
        let shown = if accepted { result } else { playing.0 };
        assert_eq!(kept, (shown, time + 1.0 / SAMPLE_RATE));
        let query = entry.query.unwrap();
        assert_eq!(query.features, pending);
        assert_eq!(query.accepted, accepted);
        assert_eq!(query.candidates[0].clip_index, result);
        check_candidates(db, &query, &config, 8);
    }
}

/// A machine playing an asynchronous MotionMatch node over `database` in
/// state "m" and the rest pose in "r": "leave" switches to "r" at once, and
/// clearing it switches back.
fn leaving(database: AssetId) -> AnimationGraph {
    let id = AnimationNodeId;
    let state = |name: &str, pose| AnimationStateDescriptor {
        name: name.into(),
        pose: id(pose),
        tags: Vec::new(),
    };
    let when = |source: &str, target: &str, expected| AnimationTransitionDescriptor {
        source: AnimationTransitionSourceDescriptor::State(source.into()),
        target: target.into(),
        condition: AnimationConditionDescriptor::Bool {
            parameter: AnimationParameterId(1),
            expected,
        },
        duration: 0.0,
        priority: 0,
        interruptible: false,
    };
    let config = AnimationMotionMatchDescriptor {
        pose_weight: 1.0,
        trajectory_weight: 1.0,
        query_rate: 1,
        inertialize_duration: 0.0,
        change_threshold: 0.0,
        async_queries: true,
        desired_velocity_parameter: None,
        desired_facing_parameter: None,
        steering_half_life: DEFAULT_STEERING_HALF_LIFE,
    };
    compile_descriptor(&AnimationGraphDescriptor {
        skeleton_id: AssetId::NIL,
        parameters: vec![AnimationParameterDescriptor {
            id: AnimationParameterId(1),
            name: "leave".into(),
            default_value: AnimationParameterDefault::Bool(false),
        }],
        slots: Vec::new(),
        nodes: vec![
            AnimationNodeDescriptor::MotionMatch {
                id: id(1),
                database_id: database,
                config,
            },
            AnimationNodeDescriptor::RestPose { id: id(2) },
            AnimationNodeDescriptor::StateMachine {
                id: id(3),
                states: vec![state("m", 1), state("r", 2)],
                transitions: vec![when("m", "r", true), when("r", "m", false)],
            },
        ],
        output: id(3),
    })
    .expect("compile graph")
}

#[test]
fn a_record_drops_when_its_state_stops_running() {
    let fixture = fixture();
    let history = fixture.history(WALK, 1.0, Mat4::IDENTITY);
    let queries = MotionMatchAsyncQueries::default();
    let context = EvalContext {
        motion_match_async_queries: Some(&queries),
        ..fixture.context(&fixture.skeleton, history.global)
    };
    let graph = leaving(fixture.database_id);
    let (node, state_offset) = graph
        .nodes
        .iter()
        .enumerate()
        .find_map(|(index, node)| match node {
            GraphNode::MotionMatch { state_offset, .. } => Some((index as u16, *state_offset)),
            _ => None,
        })
        .unwrap();
    let mut params = AnimationParameters::new(&graph.parameter_layout);
    let mut instance = history.instance();
    instance.state = vec![0; graph.state_size as usize];
    let mut debug = AnimatorDebug3D::default();
    // Whether each recorded entry holds a query.
    let mut step = |params: &AnimationParameters, instance: &mut GraphInstance| {
        record(&graph.nodes, instance, params, &context, &mut debug);
        let recorded = entries(&debug);
        for entry in recorded {
            assert_eq!((entry.node, entry.database), (node, fixture.database_id));
            assert_eq!(
                (entry.clip_index, entry.cursor),
                stored(instance, state_offset)
            );
        }
        let queried = recorded.iter().map(|entry| entry.query.is_some());
        queried.collect::<Vec<_>>()
    };
    // Requested, then consumed.
    assert_eq!(step(&params, &mut instance), [false]);
    assert_eq!(step(&params, &mut instance), [true]);
    // The evaluation leaving "m" still ran it, and consumed a result.
    assert!(params.set_bool(&graph.parameter_layout, "leave", true));
    assert_eq!(step(&params, &mut instance), [true]);
    assert!(step(&params, &mut instance).is_empty());
    // Entering "m" again starts over: its request in flight was dropped.
    assert!(params.set_bool(&graph.parameter_layout, "leave", false));
    assert_eq!(step(&params, &mut instance), [false]);
    assert_eq!(step(&params, &mut instance), [true]);
}

#[test]
fn a_record_is_not_carried_to_another_database() {
    let mut fixture = fixture();
    let copy = AssetId::new();
    load(&mut fixture.server, copy, &fixture.database);
    let history = fixture.history(WALK, 1.0, Mat4::IDENTITY);
    let context = fixture.context(&fixture.skeleton, history.global);
    let config = MotionMatchConfig {
        query_rate: 3,
        ..config(false)
    };
    let params = no_parameters();
    let mut instance = history.instance();
    let mut debug = AnimatorDebug3D::default();
    record(
        &motion_match(fixture.database_id, &config),
        &mut instance,
        &params,
        &context,
        &mut debug,
    );
    assert!(entries(&debug)[0].query.is_some());
    // No boundary: the node plays on, now from the copy.
    for _ in 0..2 {
        record(
            &motion_match(copy, &config),
            &mut instance,
            &params,
            &context,
            &mut debug,
        );
        let entry = &entries(&debug)[0];
        assert_eq!((entry.database, entry.query.as_ref()), (copy, None));
    }
}
