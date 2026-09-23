use super::*;
use crate::graph::node::DEFAULT_STEERING_HALF_LIFE;
use crate::motion_matching::features::{FeatureWeights, MotionFeatureSchema};
use crate::skeleton::{BoneTransform, Skeleton};
use acacia_core::AssetId;
use glam::Mat4;

fn make_config() -> MotionMatchConfig {
    MotionMatchConfig {
        pose_weight: 1.0,
        trajectory_weight: 1.0,
        query_rate: 1,
        inertialize_duration: 0.1,
        change_threshold: 0.0,
        async_queries: false,
        desired_velocity_param: None,
        desired_facing_param: None,
        steering_half_life: DEFAULT_STEERING_HALF_LIFE,
    }
}

/// One clip per frame, sampled every half second; each frame is the six pose
/// values of the single schema bone.
fn database(frames: &[[f32; 6]], tags: &[TagMask]) -> MotionDatabase {
    let skeleton = Skeleton::new(
        vec!["root".into()],
        vec![-1],
        vec![BoneTransform::IDENTITY],
        vec![Mat4::IDENTITY],
    );
    let schema = MotionFeatureSchema::new(
        AssetId::NIL,
        &skeleton,
        vec![0],
        Vec::new(),
        FeatureWeights::default(),
    )
    .unwrap();
    let mut db = MotionDatabase::new(schema, 30.0);
    db.clips = frames.iter().map(|_| AssetId::new().into()).collect();
    db.features = frames.as_flattened().to_vec();
    db.clip_indices = (0..frames.len() as u16).collect();
    db.clip_times = (0..frames.len()).map(|frame| frame as f32 * 0.5).collect();
    db.tags = tags.to_vec();
    db.frame_count = frames.len() as u32;
    db
}

#[test]
fn test_query_empty_database() {
    let db = database(&[], &[]);
    assert!(query_database(&db, &[0.0; 6], 0, &make_config()).is_none());
}

#[test]
fn test_query_finds_best_match() {
    let far = [10.0, 10.0, 10.0, 0.0, 0.0, 0.0];
    let mid = [1.0, 1.0, 1.0, 0.0, 0.0, 0.0];
    let db = database(&[far, [0.0; 6], mid], &[0, 0, 0]);

    let result = query_database(&db, &[0.0; 6], 0, &make_config()).unwrap();
    assert_eq!(result.clip_index, 1);
    assert_eq!(result.time, 0.5);
    assert_eq!(result.cost, 0.0);
}

#[test]
fn test_query_tag_filtering() {
    // Frame 0 is the closer match but lacks tag bit 1.
    let mut db = database(&[[0.0; 6], [0.1, 0.0, 0.0, 0.0, 0.0, 0.0]], &[0b01, 0b11]);
    db.tag_names = vec!["walk".to_string(), "grounded".to_string()];

    let result = query_database(&db, &[0.0; 6], 0b11, &make_config()).unwrap();
    assert_eq!(result.clip_index, 1);
}

#[test]
fn queries_of_another_dimension_match_nothing() {
    let db = database(&[[0.0; 6]], &[0]);
    let config = make_config();
    for query in [&[0.0; 5][..], &[0.0; 7][..], &[][..]] {
        assert!(query_database(&db, query, 0, &config).is_none());
        assert_eq!(frame_cost(&db, 0, query, &config), None);
    }
    assert_eq!(frame_cost(&db, 1, &[0.0; 6], &config), None);
}

#[test]
fn frame_cost_and_nearest_frame_use_the_query_metric() {
    let mut db = database(
        &[[4.0; 6], [2.0, 0.0, 0.0, 0.0, 0.0, 0.0], [0.0; 6]],
        &[0, 0, 0],
    );
    db.clip_indices = vec![0, 0, 1];
    db.clip_times = vec![0.0, 0.5, 0.0];
    let config = make_config();
    let query = [0.0; 6];

    assert_eq!(nearest_frame(&db, 0, 0.4), Some(1));
    assert_eq!(nearest_frame(&db, 0, 0.1), Some(0));
    assert_eq!(nearest_frame(&db, 1, 0.9), Some(2));
    assert_eq!(nearest_frame(&db, 2, 0.0), None);
    assert_eq!(frame_cost(&db, 1, &query, &config), Some(4.0));
    let best = query_database(&db, &query, 0, &config).unwrap();
    assert_eq!(frame_cost(&db, 2, &query, &config), Some(best.cost));
    assert_eq!((best.clip_index, best.time), (1, 0.0));
}
