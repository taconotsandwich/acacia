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
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use glam::Vec3;

    fn make_config() -> MotionMatchConfig {
        MotionMatchConfig {
            pose_weight: 1.0,
            trajectory_weight: 1.0,
            query_rate: 1,
            inertialize_duration: 0.1,
            change_threshold: 0.0,
            async_queries: false,
        }
    }

    #[test]
    fn test_query_empty_database() {
        let db = MotionDatabase::new(AssetId::default(), 30.0);
        let pose = PoseFeature::default();
        let traj = TrajectoryFeature::default();
        let config = make_config();

        let result = query_database(&db, &pose, &traj, 0, &config);
        assert!(result.is_none());
    }

    #[test]
    fn test_query_finds_best_match() {
        let mut db = MotionDatabase::new(AssetId::default(), 30.0);
        db.frame_count = 3;

        // Frame 0: far from query
        let mut far_pose = PoseFeature::default();
        far_pose.joint_positions[0] = Vec3::new(10.0, 10.0, 10.0);

        // Frame 1: close to query (all zeros)
        let close_pose = PoseFeature::default();

        // Frame 2: medium distance
        let mut mid_pose = PoseFeature::default();
        mid_pose.joint_positions[0] = Vec3::new(1.0, 1.0, 1.0);

        db.pose_features = vec![far_pose, close_pose, mid_pose];
        db.trajectory_features = vec![
            TrajectoryFeature::default(),
            TrajectoryFeature::default(),
            TrajectoryFeature::default(),
        ];
        db.clip_indices = vec![0, 1, 2];
        db.clip_times = vec![0.0, 0.5, 1.0];
        db.tags = vec![0, 0, 0]; // no tags required

        let pose = PoseFeature::default();
        let traj = TrajectoryFeature::default();
        let config = make_config();

        let result = query_database(&db, &pose, &traj, 0, &config).unwrap();
        assert_eq!(result.clip_index, 1);
        assert_eq!(result.time, 0.5);
        assert_eq!(result.cost, 0.0);
    }

    #[test]
    fn test_query_tag_filtering() {
        let mut db = MotionDatabase::new(AssetId::default(), 30.0);
        db.frame_count = 2;

        // Frame 0: perfect pose match, but wrong tag
        db.pose_features = vec![PoseFeature::default(), PoseFeature::default()];
        db.trajectory_features = vec![TrajectoryFeature::default(), TrajectoryFeature::default()];
        db.clip_indices = vec![0, 1];
        db.clip_times = vec![0.0, 1.0];

        // Frame 0 has tag bit 0, frame 1 has tag bits 0 and 1.
        db.tags = vec![0b01, 0b11];
        db.tag_names = vec!["walk".to_string(), "grounded".to_string()];

        // Make frame 1 slightly worse in pose distance so without filtering frame 0 would win.
        db.pose_features[1].joint_positions[0] = Vec3::new(0.1, 0.0, 0.0);

        let pose = PoseFeature::default();
        let traj = TrajectoryFeature::default();
        let config = make_config();

        // Require both tags -- only frame 1 matches.
        let tag_mask: TagMask = 0b11;
        let result = query_database(&db, &pose, &traj, tag_mask, &config).unwrap();
        assert_eq!(result.clip_index, 1);
    }
}
