use serde::{Deserialize, Serialize};

/// A named synchronization marker at a specific time within a clip.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncMarker {
    pub name: String,
    pub time: f32,
}

/// Configuration for a sync group that keeps multiple animations in lock-step.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncGroupConfig {
    pub group_name: String,
    pub marker_based: bool,
}

/// Given the leader's current time and markers, compute the follower's adjusted time.
/// If `marker_based` is true, sync by matching marker names.
/// If `marker_based` is false, sync by normalized time (`leader_time / leader_duration * follower_duration`).
pub fn compute_sync_time(
    leader_time: f32,
    leader_markers: &[SyncMarker],
    follower_markers: &[SyncMarker],
    leader_duration: f32,
    follower_duration: f32,
    marker_based: bool,
) -> f32 {
    if !marker_based {
        return normalized_time_sync(leader_time, leader_duration, follower_duration);
    }

    // Marker-based sync: find the two consecutive leader markers that bracket leader_time.
    if leader_markers.len() < 2 {
        return normalized_time_sync(leader_time, leader_duration, follower_duration);
    }

    // Find the segment: the last marker whose time <= leader_time.
    let mut lower_idx = None;
    for (i, m) in leader_markers.iter().enumerate() {
        if m.time <= leader_time {
            lower_idx = Some(i);
        } else {
            break;
        }
    }

    let lower_idx = match lower_idx {
        Some(i) if i + 1 < leader_markers.len() => i,
        // leader_time is before the first marker or at/past the last — fall back.
        _ => return normalized_time_sync(leader_time, leader_duration, follower_duration),
    };

    let leader_lower = &leader_markers[lower_idx];
    let leader_upper = &leader_markers[lower_idx + 1];

    // Compute normalized position between the two leader markers.
    let segment_duration = leader_upper.time - leader_lower.time;
    let alpha = if segment_duration > 0.0 {
        (leader_time - leader_lower.time) / segment_duration
    } else {
        0.0
    };

    // Find the matching follower markers by name.
    let follower_lower = follower_markers
        .iter()
        .find(|m| m.name == leader_lower.name);
    let follower_upper = follower_markers
        .iter()
        .find(|m| m.name == leader_upper.name);

    match (follower_lower, follower_upper) {
        (Some(fl), Some(fu)) => fl.time + alpha * (fu.time - fl.time),
        _ => normalized_time_sync(leader_time, leader_duration, follower_duration),
    }
}

fn normalized_time_sync(leader_time: f32, leader_duration: f32, follower_duration: f32) -> f32 {
    if leader_duration == 0.0 {
        return 0.0;
    }
    leader_time / leader_duration * follower_duration
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalized_time_sync() {
        // Leader at 50% through a 4s clip -> follower should be at 50% of 6s = 3s.
        let result = compute_sync_time(2.0, &[], &[], 4.0, 6.0, false);
        assert!((result - 3.0).abs() < 1e-5);
    }

    #[test]
    fn test_marker_based_sync() {
        let leader_markers = vec![
            SyncMarker {
                name: "foot_down".into(),
                time: 0.5,
            },
            SyncMarker {
                name: "foot_up".into(),
                time: 1.5,
            },
        ];
        let follower_markers = vec![
            SyncMarker {
                name: "foot_down".into(),
                time: 1.0,
            },
            SyncMarker {
                name: "foot_up".into(),
                time: 2.0,
            },
        ];

        // Leader at time 1.0 is halfway between markers 0.5 and 1.5 (alpha = 0.5).
        // Follower should be halfway between 1.0 and 2.0 = 1.5.
        let result = compute_sync_time(1.0, &leader_markers, &follower_markers, 2.0, 3.0, true);
        assert!((result - 1.5).abs() < 1e-5);
    }

    #[test]
    fn test_marker_fallback() {
        let leader_markers = vec![
            SyncMarker {
                name: "A".into(),
                time: 0.0,
            },
            SyncMarker {
                name: "B".into(),
                time: 1.0,
            },
        ];
        // Follower has different marker names — should fall back to normalized time.
        let follower_markers = vec![
            SyncMarker {
                name: "X".into(),
                time: 0.0,
            },
            SyncMarker {
                name: "Y".into(),
                time: 2.0,
            },
        ];

        // Leader at 0.5 in a 2.0s clip, follower is 4.0s => normalized = 0.5/2.0*4.0 = 1.0.
        let result = compute_sync_time(0.5, &leader_markers, &follower_markers, 2.0, 4.0, true);
        assert!((result - 1.0).abs() < 1e-5);
    }
}
