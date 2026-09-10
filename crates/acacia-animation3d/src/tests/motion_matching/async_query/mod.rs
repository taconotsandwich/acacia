use super::*;
use crate::graph::node::MotionMatchConfig;

fn test_config() -> MotionMatchConfig {
    MotionMatchConfig {
        pose_weight: 1.0,
        trajectory_weight: 1.0,
        query_rate: 1,
        inertialize_duration: 0.1,
        change_threshold: 0.0,
        async_queries: true,
    }
}

fn test_database(clip_id: AssetId) -> MotionDatabase {
    MotionDatabase {
        skeleton_id: AssetId::NIL,
        clips: vec![clip_id.into()],
        pose_features: vec![PoseFeature::default()],
        trajectory_features: vec![TrajectoryFeature::default()],
        clip_indices: vec![0],
        clip_times: vec![0.25],
        tags: vec![0],
        tag_names: Vec::new(),
        sample_rate: 30.0,
        frame_count: 1,
    }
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
    let request = MotionMatchRequest {
        database_id: key.database_id,
        pose: PoseFeature::default(),
        trajectory: TrajectoryFeature::default(),
        tag_mask: 0,
        config: test_config(),
    };
    queries.request(key, database.clone(), &request);
    let result = queries.complete(key, &database, &request).unwrap();
    assert_eq!(result.clip_index, 0);
    assert!((result.time - 0.25).abs() < 1e-6);
    queries.request(key, database.clone(), &request);
    queries.cancel_entity(key.entity);
    let replay = queries.complete(key, &database, &request).unwrap();
    assert_eq!(
        (
            result.clip_index,
            result.time.to_bits(),
            result.cost.to_bits()
        ),
        (
            replay.clip_index,
            replay.time.to_bits(),
            replay.cost.to_bits()
        )
    );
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
    let request = MotionMatchRequest {
        database_id: key.database_id,
        pose: PoseFeature::default(),
        trajectory: TrajectoryFeature::default(),
        tag_mask: 0,
        config: test_config(),
    };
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
    let request = MotionMatchRequest {
        database_id: key.database_id,
        pose: PoseFeature::default(),
        trajectory: TrajectoryFeature::default(),
        tag_mask: 0,
        config: test_config(),
    };
    queries.request(key, database.clone(), &request);
    queries.request(other, database.clone(), &request);
    queries.cancel_entity(key.entity);
    assert!(queries.slots.lock().unwrap().contains_key(&other));
    let mut different = request.clone();
    different.tag_mask = 1;
    assert!(queries.complete(other, &database, &different).is_none());
}
