//! An async query completes one query period late: the result consumed at a
//! boundary was selected for the previous boundary's query. The node weighs it
//! against the frame it plays on the current query.

use super::*;

/// Mid-clip, so every clip's trajectory stays inside the clip.
const MID: f32 = 1.0;

/// Evaluate an async MotionMatch node once at a query boundary, playing `clip`
/// at `time` after `history`, with `pending` the query requested at the
/// previous boundary. Returns the clip it plays and its cursor.
fn complete_at_boundary(
    fixture: &Fixture,
    history: &History,
    (clip, time): (u16, f32),
    pending: Vec<f32>,
    change_threshold: f32,
) -> (u16, f32) {
    let config = MotionMatchConfig {
        change_threshold,
        ..config(true)
    };
    // The query counter stays zero: this evaluation is a boundary.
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
    let graph = [
        GraphNode::MotionMatch {
            db_id: fixture.database_id,
            config,
            state_offset: 0,
            out: 0,
        },
        GraphNode::Output { input: 0 },
    ];
    let (_, result) = play(&graph, &mut instance, &context);
    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
    (
        read_u16(&instance.state, MOTION_MATCH_CLIP_OFFSET),
        read_f32(&instance.state, MOTION_MATCH_CURSOR_OFFSET),
    )
}

#[test]
fn a_result_matching_only_the_previous_query_is_rejected() {
    let fixture = fixture();
    let db = &fixture.database;
    let config = config(true);
    let walk = nearest_frame(db, WALK, MID).unwrap();
    let time = db.clip_times[walk];
    let strafe = nearest_frame(db, STRAFE, time).unwrap();
    // The entity walks on, and the WALK frame it plays matches the current query.
    let history = fixture.history(WALK, time, Mat4::IDENTITY);
    let query = fixture.query(&history);
    assert!(frame_cost(db, walk, &query, &config).unwrap() < SAME);
    // The previous boundary asked for STRAFE's frame exactly, which answers it at zero cost.
    let pending = db.frame(strafe).unwrap().to_vec();
    let found = query_database(db, &pending, 0, &config).unwrap();
    assert_eq!(
        (found.clip_index, found.time, found.cost),
        (STRAFE, time, 0.0)
    );

    assert_eq!(
        complete_at_boundary(&fixture, &history, (WALK, time), pending, 0.0),
        (WALK, time + 1.0 / SAMPLE_RATE)
    );
}

#[test]
fn a_result_better_on_the_current_query_by_the_threshold_is_accepted() {
    let fixture = fixture();
    let db = &fixture.database;
    let config = config(true);
    let walk = nearest_frame(db, WALK, MID).unwrap();
    let time = db.clip_times[walk];
    let strafe = nearest_frame(db, STRAFE, time).unwrap();
    // The entity walks, but the node still plays STRAFE.
    let history = fixture.history(WALK, time, Mat4::IDENTITY);
    let query = fixture.query(&history);
    let cost = |frame| frame_cost(db, frame, &query, &config).unwrap();
    let threshold = (cost(strafe) - cost(walk)) / 2.0;
    // The previous boundary's query mirrors STRAFE's frame through WALK's:
    // WALK answers it, though only as closely as STRAFE matches WALK.
    let pending: Vec<f32> = db
        .frame(walk)
        .unwrap()
        .iter()
        .zip(db.frame(strafe).unwrap())
        .map(|(walk, strafe)| 2.0 * walk - strafe)
        .collect();
    let found = query_database(db, &pending, 0, &config).unwrap();
    assert_eq!((found.clip_index, found.time), (WALK, time));
    // Judged by the cost it was selected with, WALK gains less than the threshold.
    assert!(cost(strafe) - found.cost < threshold);

    assert_eq!(
        complete_at_boundary(&fixture, &history, (STRAFE, time), pending, threshold),
        (WALK, time + 1.0 / SAMPLE_RATE)
    );
}
