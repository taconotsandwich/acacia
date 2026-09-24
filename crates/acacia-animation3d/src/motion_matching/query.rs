use super::database::{MotionDatabase, TagMask};
use crate::graph::node::MotionMatchConfig;

/// Result of a motion matching query.
#[derive(Debug, Clone, Copy)]
pub struct MotionMatchResult {
    /// The database frame whose features produced `cost`.
    pub frame: usize,
    pub clip_index: u16,
    pub time: f32,
    pub cost: f32,
}

/// Query the motion database for the lowest-cost frame.
///
/// `query` must be encoded with the database's schema; a query of any other
/// length matches nothing. Only frames carrying every bit of `tag_mask` are
/// considered.
pub fn query_database(
    db: &MotionDatabase,
    query: &[f32],
    tag_mask: TagMask,
    config: &MotionMatchConfig,
) -> Option<MotionMatchResult> {
    let dimension = db.schema.dimension();
    if dimension == 0 || query.len() != dimension {
        return None;
    }
    let mut best: Option<MotionMatchResult> = None;
    let frames = db
        .features
        .chunks_exact(dimension)
        .zip(&db.clip_indices)
        .zip(&db.clip_times)
        .zip(&db.tags)
        .take(db.frame_count as usize)
        .enumerate();
    for (frame, (((features, &clip_index), &time), &tags)) in frames {
        if tags & tag_mask != tag_mask {
            continue;
        }
        let cost = db.schema.cost(query, features, config)?;
        if cost < best.map_or(f32::INFINITY, |best| best.cost) {
            best = Some(MotionMatchResult {
                frame,
                clip_index,
                time,
                cost,
            });
        }
    }
    best
}

/// Cost of database frame `frame` against `query`, with the same metric as [`query_database`].
pub fn frame_cost(
    db: &MotionDatabase,
    frame: usize,
    query: &[f32],
    config: &MotionMatchConfig,
) -> Option<f32> {
    db.schema.cost(query, db.frame(frame)?, config)
}

/// The frame of clip `clip_index` sampled closest to `time`.
pub fn nearest_frame(db: &MotionDatabase, clip_index: u16, time: f32) -> Option<usize> {
    db.clip_indices
        .iter()
        .zip(&db.clip_times)
        .enumerate()
        .filter(|(_, (candidate, _))| **candidate == clip_index)
        .min_by(|(_, (_, a)), (_, (_, b))| (*a - time).abs().total_cmp(&(*b - time).abs()))
        .map(|(index, _)| index)
}

#[cfg(test)]
#[path = "../tests/motion_matching/query/mod.rs"]
mod tests;
