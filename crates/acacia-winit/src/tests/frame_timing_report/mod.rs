use std::time::{Duration, Instant};

use acacia_app::LaunchValues;
use acacia_app::engine::{LaunchKey, LaunchValuesState};

use super::*;

fn launch_values(entries: &[(&str, &str)]) -> LaunchValues {
    let mut values = LaunchValues::default();
    let state = LaunchValuesState::of_mut(&mut values);
    for (key, value) in entries {
        state.set(LaunchKey::new(key).expect("valid launch key"), *value);
    }
    values
}

#[test]
fn launch_values_require_positive_samples_and_warmup() {
    assert!(FrameTimingReport::from_launch_values(&LaunchValues::default()).is_none());
    assert!(FrameTimingReport::from_launch_values(&launch_values(&[(LAUNCH_SAMPLES_KEY, "0")])).is_none());
    assert!(FrameTimingReport::from_launch_values(&launch_values(&[(LAUNCH_SAMPLES_KEY, "abc")])).is_none());
    assert!(
        FrameTimingReport::from_launch_values(&launch_values(&[(LAUNCH_SAMPLES_KEY, "10"), (LAUNCH_WARMUP_KEY, "0"),]))
            .is_none()
    );
    let report = FrameTimingReport::from_launch_values(&launch_values(&[(LAUNCH_SAMPLES_KEY, "10")]))
        .expect("positive samples enables reporter with default warmup");
    assert!(!report.is_done());
}

#[test]
fn skips_warmup_frames_and_emits_quantiles_once() {
    let mut report = FrameTimingReport::new(2, 5).expect("valid warmup and samples");
    let base = Instant::now();
    // Warmup frames: costs 99 ms should be ignored, intervals advance the clock.
    let warmup_starts = [base, base + Duration::from_millis(20)];
    for start in warmup_starts {
        assert_eq!(report.record_frame(start, start + Duration::from_millis(99)), None);
        assert!(!report.is_done());
    }
    // 5 measured frames with costs [4, 1, 5, 2, 3] ms and intervals [16, 18, 17, 20, 19] ms.
    let costs_ms = [4_u64, 1, 5, 2, 3];
    let intervals_ms = [16_u64, 18, 17, 20, 19];
    let mut current = warmup_starts[1];
    let mut emitted = None;
    for (index, (&cost_ms, &interval_ms)) in costs_ms.iter().zip(&intervals_ms).enumerate() {
        current += Duration::from_millis(interval_ms);
        let result = report.record_frame(current, current + Duration::from_millis(cost_ms));
        if index + 1 < costs_ms.len() {
            assert_eq!(result, None);
            assert!(!report.is_done());
        } else {
            emitted = result;
            assert!(report.is_done());
        }
    }
    let line = emitted.expect("final sample emits summary line");
    assert_eq!(
        line,
        FrameTimingSummary {
            median_ns: 3_000_000,
            p90_ns: 5_000_000,
            interval_ns: 18_000_000,
            samples: 5,
            warmup: 2,
        }
        .to_log_line()
    );
    // Subsequent frames after completion emit nothing.
    let after = current + Duration::from_millis(16);
    assert_eq!(report.record_frame(after, after + Duration::from_millis(2)), None);
    assert!(report.is_done());
}
