use std::time::Duration;

use acacia_net::inspection::{NetInspection, NetStatsSnapshot};

use super::*;

fn capture(play: &str, received: u64, sent: u64) -> SessionCapture {
    SessionCapture {
        play: play.to_owned(),
        inspection: NetInspection {
            stats: Some(NetStatsSnapshot {
                bytes_received: received,
                bytes_sent: sent,
                ..NetStatsSnapshot::default()
            }),
            ..NetInspection::default()
        },
    }
}

fn sample(play: &str, received: u64, sent: u64, at: Instant) -> TrafficSample {
    TrafficSample::new(&capture(play, received, sent), at).expect("the capture counts")
}

#[test]
fn a_rate_is_what_two_captures_differ_by_over_the_time_between_them() {
    let start = Instant::now();
    let earlier = sample("first", 100, 1_000, start);
    let later = start + Duration::from_millis(250);

    assert_eq!(
        sample("first", 600, 1_100, later).since(&earlier),
        Some(Traffic {
            received: 2_000.0,
            sent: 400.0
        })
    );
    assert_eq!(
        sample("first", 100, 1_000, later).since(&earlier),
        Some(Traffic {
            received: 0.0,
            sent: 0.0
        })
    );
}

#[test]
fn counters_that_start_again_tell_no_rate() {
    let start = Instant::now();
    let earlier = sample("first", 100, 1_000, start);
    let later = start + Duration::from_secs(1);

    assert_eq!(sample("second", 5_000, 5_000, later).since(&earlier), None);
    assert_eq!(sample("first", 99, 1_000, later).since(&earlier), None);
    assert_eq!(sample("first", 100, 999, later).since(&earlier), None);
}

#[test]
fn captures_of_one_moment_tell_no_rate() {
    let start = Instant::now();
    let earlier = sample("first", 100, 1_000, start);

    assert_eq!(sample("first", 200, 2_000, start).since(&earlier), None);
    let before = sample("first", 200, 2_000, start + Duration::from_secs(1));
    assert_eq!(earlier.since(&before), None);
}

#[test]
fn a_game_that_counts_nothing_has_no_sample() {
    let mut capture = capture("first", 1, 1);
    capture.inspection.stats = None;

    assert!(TrafficSample::new(&capture, Instant::now()).is_none());
}

#[test]
fn a_rate_is_written_in_the_unit_that_fits_it() {
    for (rate, text) in [
        (0.0, "0 B/s"),
        (999.0, "999 B/s"),
        (1_000.0, "1.0 kB/s"),
        (12_340.0, "12.3 kB/s"),
        (1_000_000.0, "1.0 MB/s"),
        (2_500_000.0, "2.5 MB/s"),
    ] {
        assert_eq!(bytes_per_second(rate), text);
    }
}
