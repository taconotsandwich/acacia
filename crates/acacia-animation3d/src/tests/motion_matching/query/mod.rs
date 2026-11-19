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

#[test]
fn results_name_the_frame_that_produced_their_cost() {
    let mut db = database(
        &[
            [4.0; 6],
            [2.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            [0.0; 6],
            [0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
        ],
        &[0b01, 0b11, 0b10, 0b01],
    );
    // Clip 1's frames come first, so frame indices are not clip indices.
    db.clip_indices = vec![1, 1, 0, 0];
    db.clip_times = vec![0.0, 0.5, 0.0, 0.5];
    let config = make_config();
    let near = [0.1, 0.2, 0.0, 0.0, 0.0, 0.3];
    let mut frames = Vec::new();
    for (query, tag_mask) in [(near, 0), (near, 0b01), (near, 0b11), ([3.9; 6], 0)] {
        let result = query_database(&db, &query, tag_mask, &config).unwrap();
        assert_eq!(
            (db.clip_indices[result.frame], db.clip_times[result.frame]),
            (result.clip_index, result.time)
        );
        assert_eq!(
            frame_cost(&db, result.frame, &query, &config).map(f32::to_bits),
            Some(result.cost.to_bits())
        );
        frames.push(result.frame);
    }
    // The closest frame, then the closest carrying every tag of the mask.
    assert_eq!(frames, [2, 3, 1, 0]);
}

/// `rank_database` into a vector holding a stale result, as the frame and cost
/// of each ranked result; each result names its frame's clip and time.
fn ranked(
    db: &MotionDatabase,
    query: &[f32],
    tag_mask: TagMask,
    limit: usize,
) -> Vec<(usize, f32)> {
    let mut out = vec![MotionMatchResult {
        frame: 99,
        clip_index: 99,
        time: 9.0,
        cost: -1.0,
    }];
    rank_database(db, query, tag_mask, &make_config(), limit, &mut out);
    for result in &out {
        assert_eq!(
            (result.clip_index, result.time),
            (db.clip_indices[result.frame], db.clip_times[result.frame])
        );
    }
    out.iter()
        .map(|result| (result.frame, result.cost))
        .collect()
}

/// Frames apart from the origin by each of `offsets` along the first dimension.
fn along_x(offsets: &[f32]) -> Vec<[f32; 6]> {
    offsets
        .iter()
        .map(|&x| [x, 0.0, 0.0, 0.0, 0.0, 0.0])
        .collect()
}

#[test]
fn ranking_is_by_cost_with_ties_to_the_earlier_frame_up_to_the_limit() {
    let db = database(&along_x(&[2.0, 1.0, 0.0, -1.0, -2.0]), &[0; 5]);
    let query = [0.0; 6];
    let all = [(2, 0.0), (1, 1.0), (3, 1.0), (0, 4.0), (4, 4.0)];
    assert_eq!(ranked(&db, &query, 0, 8), all);
    // A tie at the limit keeps the earlier frame: 1 over 3, then 0 over 4.
    for limit in 0..=all.len() {
        assert_eq!(ranked(&db, &query, 0, limit), all[..limit]);
    }
}

#[test]
fn ranking_considers_the_frames_query_database_does() {
    let db = database(
        &along_x(&[2.0, 1.0, 0.0, -1.0, -2.0]),
        &[0b01, 0b10, 0b11, 0b01, 0b11],
    );
    let config = make_config();
    assert_eq!(
        ranked(&db, &[0.0; 6], 0b10, 8),
        [(2, 0.0), (1, 1.0), (4, 4.0)]
    );
    assert_eq!(ranked(&db, &[0.0; 6], 0b11, 8), [(2, 0.0), (4, 4.0)]);
    for (query, tag_mask) in [(0.0, 0), (1.6, 0), (1.6, 0b10), (-3.0, 0b01), (0.4, 0b11)] {
        let query = along_x(&[query])[0];
        let best = query_database(&db, &query, tag_mask, &config).unwrap();
        let first = ranked(&db, &query, tag_mask, 3)[0];
        assert_eq!(
            (first.0, first.1.to_bits()),
            (best.frame, best.cost.to_bits())
        );
    }
}

#[test]
fn ranking_leaves_out_frames_that_cost_nan_or_infinity() {
    let db = database(
        &along_x(&[f32::NAN, 1.0, f32::INFINITY, 0.0, f32::NEG_INFINITY]),
        &[0; 5],
    );
    assert_eq!(ranked(&db, &[0.0; 6], 0, 8), [(3, 0.0), (1, 1.0)]);
    let unmatched = database(&along_x(&[f32::NAN, f32::INFINITY]), &[0; 2]);
    assert!(ranked(&unmatched, &[0.0; 6], 0, 8).is_empty());
    assert!(query_database(&unmatched, &[0.0; 6], 0, &make_config()).is_none());
}

#[test]
fn ranking_a_query_of_another_dimension_clears_the_output() {
    let db = database(&along_x(&[0.0, 1.0]), &[0; 2]);
    for query in [&[0.0; 5][..], &[0.0; 7][..], &[][..]] {
        assert!(ranked(&db, query, 0, 8).is_empty());
    }
}
