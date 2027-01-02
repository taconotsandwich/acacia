use super::*;
use crate::graph::node::{DEFAULT_STEERING_HALF_LIFE, MotionMatchConfig};
use crate::motion_matching::features::{FeatureWeights, MotionFeatureSchema};
use crate::skeleton::{BoneTransform, Skeleton3D};
use acacia_core::engine::EntityBits;
use glam::Mat4;
use std::sync::mpsc;
use std::time::Duration;

fn test_config() -> MotionMatchConfig {
    MotionMatchConfig {
        pose_weight: 1.0,
        trajectory_weight: 1.0,
        query_rate: 1,
        inertialize_duration: 0.1,
        change_threshold: 0.0,
        async_queries: true,
        desired_velocity_param: None,
        desired_facing_param: None,
        steering_half_life: DEFAULT_STEERING_HALF_LIFE,
    }
}

/// Two frames of one clip, each a single trajectory sample (position, facing).
fn test_database(clip_id: AssetId) -> MotionDatabase {
    let skeleton = Skeleton3D::new(
        vec!["root".into()],
        vec![-1],
        vec![BoneTransform::IDENTITY],
        vec![Mat4::IDENTITY],
    );
    let schema = MotionFeatureSchema::new(
        AssetId::NIL,
        &skeleton,
        Vec::new(),
        vec![0.5],
        FeatureWeights::default(),
    )
    .unwrap();
    let mut database = MotionDatabase::new(schema, 30.0);
    database.clips = vec![clip_id.into()];
    database.features = vec![1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 1.0];
    database.clip_indices = vec![0, 0];
    database.clip_times = vec![0.25, 0.5];
    database.tags = vec![0, 0];
    database.frame_count = 2;
    database
}

fn test_request(database_id: AssetId) -> MotionMatchRequest {
    MotionMatchRequest {
        database_id,
        query: vec![0.0, 1.0, 0.0, 1.0],
        tag_mask: 0,
        config: test_config(),
    }
}

fn bits(result: MotionMatchResult) -> (u16, u32, u32) {
    (result.clip_index, result.time.to_bits(), result.cost.to_bits())
}

#[test]
fn async_query_matches_recomputation_after_cancel() {
    let queries = MotionMatchAsyncQueries::default();
    let key = MotionMatchQueryKey {
        entity: Entity::new(1, 1),
        database_id: AssetId::new(),
        state_offset: 12,
    };
    let database = Arc::new(test_database(AssetId::new()));
    let request = test_request(key.database_id);
    queries.request(key, database.clone(), &request);
    let result = queries.complete(key, &database, &request).unwrap();
    assert_eq!(result.clip_index, 0);
    assert!((result.time - 0.5).abs() < 1e-6);
    queries.request(key, database.clone(), &request);
    queries.cancel_entity(key.entity);
    let replay = queries.complete(key, &database, &request).unwrap();
    assert_eq!(bits(result), bits(replay));
}

#[test]
fn sync_and_async_queries_select_the_same_frame() {
    let queries = MotionMatchAsyncQueries::default();
    let database = Arc::new(test_database(AssetId::new()));
    let key = MotionMatchQueryKey {
        entity: Entity::new(1, 1),
        database_id: AssetId::new(),
        state_offset: 0,
    };
    for query in [[0.9, 0.1, 0.0, 1.0], [0.1, 0.9, 0.0, 1.0], [0.0, 0.0, 0.0, 0.0]] {
        let request = MotionMatchRequest {
            query: query.to_vec(),
            ..test_request(key.database_id)
        };
        let sync = query_database(&database, &request.query, 0, &request.config).unwrap();
        queries.request(key, database.clone(), &request);
        let asynchronous = queries.complete(key, &database, &request).unwrap();
        assert_eq!(bits(sync), bits(asynchronous));
    }
}

#[test]
fn requests_with_empty_or_non_finite_queries_are_invalid() {
    let request = test_request(AssetId::new());
    assert!(request.is_valid());
    let mut empty = request.clone();
    empty.query.clear();
    let mut non_finite = request.clone();
    non_finite.query[1] = f32::NAN;
    let unbound = test_request(AssetId::NIL);
    for invalid in [empty, non_finite, unbound] {
        assert!(!invalid.is_valid());
    }
}

/// Queries with one worker thread, so jobs run in the order they were queued.
fn one_worker() -> MotionMatchAsyncQueries {
    MotionMatchAsyncQueries {
        slots: Mutex::default(),
        workers: WorkerPool::new("acacia-animation3d-motion-match-test", 1),
    }
}

/// Hold the one worker until the returned sender sends or drops. The handle
/// must outlive the hold: dropping it before the job starts cancels it.
fn hold_worker(queries: &MotionMatchAsyncQueries) -> (JobHandle<()>, mpsc::Sender<()>) {
    let (release, released) = mpsc::channel::<()>();
    let held = queries
        .workers
        .spawn(move || {
            let _ = released.recv();
        })
        .expect("the worker starts");
    (held, release)
}

/// Block until every job queued so far has run.
fn drain(queries: &MotionMatchAsyncQueries) {
    queries.workers.spawn(|| ()).expect("the worker starts").wait().unwrap();
}

fn entity_key(entity: u32, database_id: AssetId) -> MotionMatchQueryKey {
    MotionMatchQueryKey {
        entity: Entity::new(entity, 1),
        database_id,
        state_offset: 0,
    }
}

/// A worker that has not answered is not waited for. The request runs at
/// `complete` instead, with the answer a worker gives.
#[test]
fn completing_takes_a_ready_answer_and_never_waits_for_a_worker() {
    let database = Arc::new(test_database(AssetId::new()));
    let request = test_request(AssetId::new());
    let key = entity_key(1, request.database_id);
    let inline = bits(request.run(&database).unwrap());

    let queries = Arc::new(one_worker());
    let (_held, release) = hold_worker(&queries);
    queries.request(key, database.clone(), &request);
    let (sender, completed) = mpsc::channel();
    std::thread::spawn({
        let (queries, database, request) = (queries.clone(), database.clone(), request.clone());
        move || sender.send(queries.complete(key, &database, &request))
    });
    let answer = completed
        .recv_timeout(Duration::from_secs(10))
        .expect("complete waited for a worker that never answers");
    assert_eq!(bits(answer.unwrap()), inline);

    queries.request(key, database.clone(), &request);
    drop(release);
    drain(&queries);
    assert!(queries.lock_slots()[&key].job.is_finished(), "the worker answered");
    assert_eq!(bits(queries.complete(key, &database, &request).unwrap()), inline);
}

#[test]
fn a_slot_that_leaves_takes_its_queued_job_with_it() {
    let queries = one_worker();
    let (_held, release) = hold_worker(&queries);
    let database = Arc::new(test_database(AssetId::new()));
    let request = test_request(AssetId::new());
    let key = |entity| entity_key(entity, request.database_id);
    for entity in 1..=4 {
        queries.request(key(entity), database.clone(), &request);
    }
    // Each slot leaves its own way while its job waits in the queue.
    assert!(queries.complete(key(1), &database, &request).is_some());
    let replacement = MotionMatchRequest {
        tag_mask: 1,
        ..request.clone()
    };
    queries.request(key(2), database.clone(), &replacement);
    queries.cancel_entity(key(3).entity);
    assert!(!queries.has_slot(key(3)));
    queries.clear();
    assert!(queries.lock_slots().is_empty());
    queries.request(key(5), database.clone(), &request);
    drop(release);
    drain(&queries);
    let slots = queries.lock_slots();
    assert_eq!(slots.len(), 1, "only the live slot stays");
    assert!(slots[&key(5)].job.is_finished());
}

#[test]
fn stale_work_cannot_override_a_restored_request_or_cancel_other_entities() {
    let queries = MotionMatchAsyncQueries::default();
    let database = Arc::new(test_database(AssetId::new()));
    let key = MotionMatchQueryKey {
        entity: Entity::new(1, 1),
        database_id: AssetId::new(),
        state_offset: 0,
    };
    let other = MotionMatchQueryKey {
        entity: Entity::new(2, 1),
        ..key
    };
    let request = test_request(key.database_id);
    queries.request(key, database.clone(), &request);
    queries.request(other, database.clone(), &request);
    queries.cancel_entity(key.entity);
    assert!(queries.lock_slots().contains_key(&other));
    let mut different = request.clone();
    different.tag_mask = 1;
    assert!(queries.complete(other, &database, &different).is_none());
}

#[test]
fn a_panicked_query_is_answered_at_complete_not_reported_as_a_miss() {
    let queries = one_worker();
    let database = Arc::new(test_database(AssetId::new()));
    let request = test_request(AssetId::new());
    let failed_key = entity_key(1, request.database_id);
    let next_key = entity_key(2, request.database_id);
    let job = queries
        .workers
        .spawn(|| -> Option<MotionMatchResult> { panic!("injected query panic") })
        .expect("the worker starts");
    queries.lock_slots().insert(
        failed_key,
        MotionMatchAsyncSlot {
            database: database.clone(),
            identity: crate::state_codec::identity(&request).unwrap(),
            job,
        },
    );
    queries.request(next_key, database.clone(), &request);
    drain(&queries);
    assert!(
        queries.lock_slots()[&next_key].job.is_finished(),
        "the worker went on after the panic"
    );
    let expected = bits(request.run(&database).unwrap());
    assert_eq!(
        bits(queries.complete(failed_key, &database, &request).unwrap()),
        expected
    );
    assert_eq!(bits(queries.complete(next_key, &database, &request).unwrap()), expected);
}
