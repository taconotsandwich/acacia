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
#[path = "tests/sync/mod.rs"]
mod tests;
