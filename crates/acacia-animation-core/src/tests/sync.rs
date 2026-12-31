use crate::sync::{SyncMarker, compute_sync_time, synced_follower_cursor};

#[test]
fn test_normalized_time_sync() {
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

    let result = compute_sync_time(0.5, &leader_markers, &follower_markers, 2.0, 4.0, true);
    assert!((result - 1.0).abs() < 1e-5);
}

/// The cursor a follower of `duration` moves to from `previous`, synced by
/// normalized time to a leader of one second at `leader_time`.
fn follow(previous: f32, leader_time: f32, duration: f32) -> f32 {
    synced_follower_cursor(previous, leader_time, &[], &[], 1.0, duration, false)
}

#[test]
fn a_follower_stays_in_its_cycle_until_the_synced_time_wraps() {
    assert_eq!(follow(4.5, 0.5, 2.0), 5.0);
    assert_eq!(follow(5.5, 0.25, 2.0), 6.5);
}

#[test]
fn a_follower_shorter_than_the_cursors_precision_ends_at_or_after_its_cursor() {
    for (previous, leader_time) in [(20_000.0_f32, 0.5), (f32::from_bits(20_000.0_f32.to_bits() + 44), 0.0)] {
        let cursor = follow(previous, leader_time, 0.0005);
        assert!(
            cursor + f32::EPSILON >= previous && cursor - previous < 0.01,
            "{cursor} from {previous}"
        );
    }
}

#[test]
fn a_follower_without_a_length_or_a_finite_cursor_takes_the_synced_time() {
    assert_eq!(follow(20_000.0, 0.5, 0.0), 0.0);
    assert_eq!(follow(f32::INFINITY, 0.5, 2.0), 1.0);
}
