use super::database::{MotionDatabase, PoseFeature, TagMask, TrajectoryFeature};
use crate::graph::node::MotionMatchConfig;

/// Result of a motion matching query.
#[derive(Debug, Clone, Copy)]
pub struct MotionMatchResult {
    pub clip_index: u16,
    pub time: f32,
    pub cost: f32,
}

/// Query the motion database for the best matching frame.
///
/// Computes weighted Euclidean distance:
/// cost = pose_weight * dist(pose, db_pose) + trajectory_weight * dist(traj, db_traj)
/// Filters by tag_mask (bitwise AND -- only frames matching all required tags are considered).
pub fn query_database(
    db: &MotionDatabase,
    pose: &PoseFeature,
    trajectory: &TrajectoryFeature,
    tag_mask: TagMask,
    config: &MotionMatchConfig,
) -> Option<MotionMatchResult> {
    if db.frame_count == 0 {
        return None;
    }

    let mut best_cost = f32::MAX;
    let mut best_index: usize = 0;

    for i in 0..db.frame_count as usize {
        // Filter by required tags.
        let frame_tags = db.tags[i];
        if frame_tags & tag_mask != tag_mask {
            continue;
        }

        // Compute pose distance: sum of squared distances for joint positions + velocities.
        let db_pose = &db.pose_features[i];
        let mut pose_dist = 0.0_f32;
        for j in 0..6 {
            pose_dist += pose.joint_positions[j].distance_squared(db_pose.joint_positions[j]);
            pose_dist += pose.joint_velocities[j].distance_squared(db_pose.joint_velocities[j]);
        }

        // Compute trajectory distance: sum of squared distances for future positions + facings.
        let db_traj = &db.trajectory_features[i];
        let mut traj_dist = 0.0_f32;
        for j in 0..4 {
            traj_dist +=
                trajectory.future_positions[j].distance_squared(db_traj.future_positions[j]);
            traj_dist += trajectory.future_facings[j].distance_squared(db_traj.future_facings[j]);
        }

        let cost = config.pose_weight * pose_dist + config.trajectory_weight * traj_dist;

        if cost < best_cost {
            best_cost = cost;
            best_index = i;
        }
    }

    if best_cost == f32::MAX {
        return None;
    }

    Some(MotionMatchResult {
        clip_index: db.clip_indices[best_index],
        time: db.clip_times[best_index],
        cost: best_cost,
    })
}

#[cfg(test)]
#[path = "../tests/motion_matching/query/mod.rs"]
mod tests;
