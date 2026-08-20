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
