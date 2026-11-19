use super::*;
use crate::graph::node::{DEFAULT_STEERING_HALF_LIFE, MotionMatchConfig};
use crate::motion_matching::features::{FeatureWeights, MotionFeatureSchema};
use crate::skeleton::{BoneTransform, Skeleton};
use glam::Mat4;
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
    let skeleton = Skeleton::new(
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
    (
        result.clip_index,
        result.time.to_bits(),
        result.cost.to_bits(),
    )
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
    for query in [
        [0.9, 0.1, 0.0, 1.0],
        [0.1, 0.9, 0.0, 1.0],
        [0.0, 0.0, 0.0, 0.0],
    ] {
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

/// Queries whose one worker never runs: their jobs wait in the returned queue.
fn held_queue() -> (MotionMatchAsyncQueries, Receiver<MotionMatchJob>) {
    let (jobs, queue) = mpsc::channel();
    let queries = MotionMatchAsyncQueries {
        workers: OnceLock::from(MotionMatchWorkers { jobs, count: 1 }),
        ..Default::default()
    };
    (queries, queue)
}

/// Close the held queue and work through it as a worker would. Returns how
/// many jobs were answered.
fn answer_held(queries: &mut MotionMatchAsyncQueries, queue: Receiver<MotionMatchJob>) -> usize {
    drop(queries.workers.take());
    work(&Mutex::new(queue), MotionMatchRequest::run)
}

fn entity_key(entity: u32, database_id: AssetId) -> MotionMatchQueryKey {
    MotionMatchQueryKey {
        entity: Entity::new(entity, 1),
        database_id,
        state_offset: 0,
    }
}

#[test]
fn many_requests_never_start_more_workers_than_the_bound() {
    let queries = MotionMatchAsyncQueries::default();
    assert_eq!(queries.worker_count(), 0);
    let database = Arc::new(test_database(AssetId::new()));
    let request = test_request(AssetId::new());
    let keys: Vec<_> = (1..=100)
        .map(|entity| entity_key(entity, request.database_id))
        .collect();
    for &key in &keys {
        queries.request(key, database.clone(), &request);
    }
    let bound = std::thread::available_parallelism()
        .map_or(1, NonZeroUsize::get)
        .saturating_sub(1)
        .clamp(1, MAX_WORKERS);
    let workers = queries.worker_count();
    assert!(
        (1..=bound).contains(&workers),
        "{workers} workers started for a bound of {bound}"
    );
    let expected = bits(request.run(&database).unwrap());
    for key in keys {
        assert_eq!(
            bits(queries.complete(key, &database, &request).unwrap()),
            expected
        );
    }
    assert_eq!(queries.worker_count(), workers);
}

/// A worker that has not answered is not waited for. The request runs at
/// `complete` instead, with the answer a worker gives.
#[test]
fn completing_takes_a_ready_answer_and_never_waits_for_a_worker() {
    let database = Arc::new(test_database(AssetId::new()));
    let request = test_request(AssetId::new());
    let key = entity_key(1, request.database_id);
    let inline = bits(request.run(&database).unwrap());

    let (queries, _unanswered) = held_queue();
    queries.request(key, database.clone(), &request);
    let queries = Arc::new(queries);
    let (sender, completed) = mpsc::channel();
    std::thread::spawn({
        let (queries, database, request) = (queries.clone(), database.clone(), request.clone());
        move || sender.send(queries.complete(key, &database, &request))
    });
    let answer = completed
        .recv_timeout(Duration::from_secs(10))
        .expect("complete waited for a worker that never answers");
    assert_eq!(bits(answer.unwrap()), inline);

    let (mut queries, queue) = held_queue();
    queries.request(key, database.clone(), &request);
    assert_eq!(answer_held(&mut queries, queue), 1);
    assert_eq!(
        bits(queries.complete(key, &database, &request).unwrap()),
        inline
    );
}

#[test]
fn a_dropped_slots_queued_job_never_runs() {
    let (mut queries, queue) = held_queue();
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
    assert!(queries.slots.lock().unwrap().is_empty());
    queries.request(key(5), database.clone(), &request);
    assert_eq!(
        answer_held(&mut queries, queue),
        1,
        "only the live slot's job may run"
    );
    assert!(queries.has_slot(key(5)));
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
    assert!(queries.slots.lock().unwrap().contains_key(&other));
    let mut different = request.clone();
    different.tag_mask = 1;
    assert!(queries.complete(other, &database, &different).is_none());
}

#[test]
fn a_panicking_job_does_not_remove_worker_capacity_or_publish_a_false_miss() {
    let (mut queries, queue) = held_queue();
    let database = Arc::new(test_database(AssetId::new()));
    let request = test_request(AssetId::new());
    let failed_key = entity_key(1, request.database_id);
    let next_key = entity_key(2, request.database_id);
    queries.request(failed_key, database.clone(), &request);
    queries.request(next_key, database.clone(), &request);
    drop(queries.workers.take());

    let worker = thread::spawn(move || {
        let first_job = AtomicBool::new(true);
        work(&Mutex::new(queue), |request, database| {
            assert!(
                !first_job.swap(false, Ordering::Relaxed),
                "injected query panic"
            );
            request.run(database)
        })
    });
    assert_eq!(worker.join().expect("worker died after one bad query"), 1);
    let slots = queries.lock_slots();
    assert!(matches!(
        slots[&failed_key].receiver.try_recv(),
        Err(mpsc::TryRecvError::Disconnected)
    ));
    // The same worker processed the next job; its result is ready without fallback.
    let next = slots[&next_key].receiver.try_recv().unwrap().unwrap();
    drop(slots);
    let expected = bits(request.run(&database).unwrap());
    assert_eq!(bits(next), expected);
    assert_eq!(
        bits(queries.complete(failed_key, &database, &request).unwrap()),
        expected
    );
}
