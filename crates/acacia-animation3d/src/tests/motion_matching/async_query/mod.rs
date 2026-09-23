use super::*;
use crate::graph::node::{DEFAULT_STEERING_HALF_LIFE, MotionMatchConfig};
use crate::motion_matching::features::{FeatureWeights, MotionFeatureSchema};
use crate::skeleton::{BoneTransform, Skeleton};
use glam::Mat4;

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

#[test]
fn completing_a_delayed_worker_waits_without_holding_other_entities_hostage() {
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
    let (tx, receiver) = mpsc::channel();
    queries.slots.lock().unwrap().insert(
        key,
        MotionMatchAsyncSlot {
            database: database.clone(),
            identity: crate::state_codec::identity(&request),
            receiver,
        },
    );
    queries.request(other, database.clone(), &request);
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| queries.complete(key, &database, &request));
        let other_result = queries.complete(other, &database, &request).unwrap();
        tx.send(Some(other_result)).unwrap();
        assert_eq!(waiting.join().unwrap().unwrap().time, other_result.time);
    });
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
