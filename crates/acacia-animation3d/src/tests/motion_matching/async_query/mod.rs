use super::*;
use crate::graph::node::MotionMatchConfig;
use std::time::Duration;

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
fn async_query_completes_without_blocking_caller() {
    let queries = MotionMatchAsyncQueries::default();
    let key = MotionMatchQueryKey {
        entity: Entity::new(1, 1),
        database_id: AssetId::new(),
        state_offset: 12,
    };
    queries.request(
        key,
        Arc::new(test_database(AssetId::new())),
        PoseFeature::default(),
        TrajectoryFeature::default(),
        0,
        test_config(),
    );

    let mut result = None;
    for _ in 0..50 {
        result = queries.poll_completed(key);
        if result.is_some() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }

    let result = result.expect("async motion match query should complete");
    assert_eq!(result.clip_index, 0);
    assert!((result.time - 0.25).abs() < 1e-6);
}
