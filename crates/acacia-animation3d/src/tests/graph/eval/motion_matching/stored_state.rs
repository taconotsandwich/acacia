//! The node reads its selection and query countdown back from the state blob,
//! which a restore may fill: a countdown longer than the query rate, a clip the
//! database does not hold, or a selection whose clip fails to sample.

use super::*;

/// Mid-clip, so every clip's trajectory stays inside the clip.
const MID: f32 = 1.0;
const DT: f32 = 1.0 / SAMPLE_RATE;

fn nodes_with(database: AssetId, config: MotionMatchConfig) -> [GraphNode; 2] {
    [
        GraphNode::MotionMatch {
            db_id: database,
            config,
            state_offset: 0,
            out: 0,
        },
        GraphNode::Output { input: 0 },
    ]
}

fn every(query_rate: u8, async_queries: bool) -> MotionMatchConfig {
    MotionMatchConfig {
        query_rate,
        ..config(async_queries)
    }
}

/// The clip, cursor and query countdown in the blob.
fn stored(instance: &GraphInstance) -> (u16, f32, u16) {
    (
        read_u16(&instance.state, MOTION_MATCH_CLIP_OFFSET),
        read_f32(&instance.state, MOTION_MATCH_CURSOR_OFFSET),
        read_u16(&instance.state, MOTION_MATCH_QUERY_COUNTER_OFFSET),
    )
}

fn store(instance: &mut GraphInstance, (clip, cursor, countdown): (u16, f32, u16)) {
    write_u16(&mut instance.state, MOTION_MATCH_CLIP_OFFSET, clip);
    write_f32(&mut instance.state, MOTION_MATCH_CURSOR_OFFSET, cursor);
    write_u16(
        &mut instance.state,
        MOTION_MATCH_QUERY_COUNTER_OFFSET,
        countdown,
    );
}

/// The baked frame time nearest the middle of `clip`.
fn mid_frame(fixture: &Fixture, clip: u16) -> f32 {
    let db = &fixture.database;
    db.clip_times[nearest_frame(db, clip, MID).unwrap()]
}

#[test]
fn a_countdown_longer_than_the_query_rate_ends_at_the_rate() {
    let fixture = fixture();
    let time = mid_frame(&fixture, WALK);
    let history = fixture.history(WALK, time, Mat4::IDENTITY);
    let queries = MotionMatchAsyncQueries::default();
    let context = EvalContext {
        motion_match_async_queries: Some(&queries),
        ..fixture.context(&fixture.skeleton, history.global)
    };
    for async_queries in [false, true] {
        let nodes = nodes_with(fixture.database_id, every(4, async_queries));
        for countdown in [4, 9, u16::MAX] {
            let mut instance = history.instance();
            store(&mut instance, (WALK, time, countdown));
            let countdowns: Vec<u16> = (0..5)
                .map(|_| {
                    let (_, result) = play(&nodes, &mut instance, &context);
                    assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
                    stored(&instance).2
                })
                .collect();
            // Every fourth evaluation queries, which restarts the countdown at 3.
            assert_eq!(
                countdowns,
                [2, 1, 0, 3, 2],
                "countdown {countdown}, async {async_queries}"
            );
        }
    }
}

#[test]
fn a_finer_lod_rate_queries_within_its_own_period() {
    let fixture = fixture();
    let history = fixture.history(WALK, mid_frame(&fixture, WALK), Mat4::IDENTITY);
    let lod = MotionMatchLodConfig {
        lod0_query_rate: 2,
        lod1_query_rate: 8,
        lod2_fallback: true,
    };
    let nodes = nodes(fixture.database_id, false);
    let mut instance = history.instance();
    let countdowns: Vec<u16> = [1, 1, 0, 0, 0]
        .into_iter()
        .map(|level| {
            let context = EvalContext {
                motion_match_lod_config: Some(&lod),
                motion_match_lod_level: level,
                ..fixture.context(&fixture.skeleton, history.global)
            };
            play(&nodes, &mut instance, &context);
            stored(&instance).2
        })
        .collect();
    // LOD 1 counts down from 7; LOD 0 queries every other evaluation.
    assert_eq!(countdowns, [7, 6, 0, 1, 0]);
}

#[test]
fn a_missing_clip_plays_the_first_clip_while_lod_disables_queries() {
    let fixture = fixture();
    let history = fixture.history(STRAFE, mid_frame(&fixture, STRAFE), Mat4::IDENTITY);
    let lod = MotionMatchLodConfig {
        lod0_query_rate: 1,
        lod1_query_rate: 4,
        lod2_fallback: true,
    };
    let queries = MotionMatchAsyncQueries::default();
    let context = EvalContext {
        motion_match_lod_config: Some(&lod),
        motion_match_lod_level: 2,
        motion_match_async_queries: Some(&queries),
        ..fixture.context(&fixture.skeleton, history.global)
    };
    for async_queries in [false, true] {
        let nodes = nodes(fixture.database_id, async_queries);
        let run = |state| {
            let mut instance = history.instance();
            store(&mut instance, state);
            let (pose, result) = play(&nodes, &mut instance, &context);
            assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
            assert!(instance.runtime.pending_motion_queries.is_empty());
            let motion = (result.root_motion.translation, result.root_motion.rotation);
            (stored(&instance), pose, motion)
        };
        let first_clip = run((WALK, 0.0, 0));
        assert_eq!(first_clip.0, (WALK, DT, 0));
        assert_ne!(first_clip.1, fixture.skeleton.rest_pose);
        assert_eq!(run((9, 0.7, 0)), first_clip, "async {async_queries}");
    }
}

#[test]
fn a_missing_clip_queries_at_once_on_both_paths() {
    let fixture = fixture();
    let time = mid_frame(&fixture, STRAFE);
    let history = fixture.history(STRAFE, time, Mat4::IDENTITY);
    let queries = MotionMatchAsyncQueries::default();
    let context = EvalContext {
        motion_match_async_queries: Some(&queries),
        ..fixture.context(&fixture.skeleton, history.global)
    };
    for async_queries in [false, true] {
        let mut instance = history.instance();
        store(&mut instance, (9, 0.7, 2));
        let nodes = nodes_with(fixture.database_id, every(4, async_queries));
        let (pose, result) = play(&nodes, &mut instance, &context);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        assert_ne!(pose, fixture.skeleton.rest_pose);
        // A synchronous query answers now. An asynchronous one answers at the
        // next boundary, and the first clip plays until then.
        let selected = if async_queries {
            (WALK, DT, 3)
        } else {
            (STRAFE, time + DT, 3)
        };
        assert_eq!(stored(&instance), selected, "async {async_queries}");
        assert_eq!(
            instance.runtime.pending_motion_queries.len(),
            usize::from(async_queries)
        );
    }
}

#[test]
fn a_clip_that_fails_to_sample_keeps_its_selection_and_countdown() {
    let fixture = fixture();
    let time = mid_frame(&fixture, STRAFE);
    let history = fixture.history(STRAFE, time, Mat4::IDENTITY);
    let queries = MotionMatchAsyncQueries::default();
    // No clip samples onto this unknown target skeleton; the database still binds.
    let context = EvalContext {
        sampling: ClipSamplingContext::new(AssetId::new(), Default::default()),
        motion_match_async_queries: Some(&queries),
        ..fixture.context(&fixture.skeleton, history.global)
    };
    for async_queries in [false, true] {
        let nodes = nodes_with(fixture.database_id, every(4, async_queries));
        let mut instance = history.instance();
        let mut countdowns = Vec::new();
        for evaluation in 0..5 {
            let (pose, result) = play(&nodes, &mut instance, &context);
            assert!(matches!(
                result.diagnostics.as_slice(),
                [ClipSampleDiagnostic {
                    error: ClipSampleError::MapRequired { .. },
                    ..
                }]
            ));
            assert_eq!(pose, fixture.skeleton.rest_pose);
            assert!(result.sampled_clips.is_empty());
            assert_eq!(result.root_motion.translation, Vec3::ZERO);
            let (clip, cursor, countdown) = stored(&instance);
            countdowns.push(countdown);
            if evaluation < 4 {
                // The selected cursor stays put, as a failing `SampleClip` does.
                // An asynchronous query answers only at the next boundary.
                let selected = if async_queries {
                    (WALK, 0.0)
                } else {
                    (STRAFE, time)
                };
                assert_eq!((clip, cursor), selected, "async {async_queries}");
            }
        }
        assert_eq!(countdowns, [3, 2, 1, 0, 3], "async {async_queries}");
    }
}
