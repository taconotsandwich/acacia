
use super::*;

/// Helper: create a Duration from microseconds.
fn dur_us(us: f64) -> Duration {
    Duration::from_secs_f64(us / 1_000_000.0)
}

#[test]
fn phase_timings_total() {
    let t = PhaseTimings {
        early_update: dur_us(100.0),
        fixed_update: dur_us(200.0),
        update: dur_us(300.0),
        late_update: dur_us(400.0),
        pre_render: dur_us(500.0),
        render: dur_us(600.0),
        post_render: dur_us(700.0),
        fixed_update_iterations: 0,
    };
    assert!((t.total_us() - 2800.0).abs() < 1.0);
}

#[test]
fn phase_timings_iter() {
    let t = PhaseTimings {
        early_update: dur_us(1.0),
        fixed_update: dur_us(2.0),
        update: dur_us(3.0),
        late_update: dur_us(4.0),
        pre_render: dur_us(5.0),
        render: dur_us(6.0),
        post_render: dur_us(7.0),
        fixed_update_iterations: 0,
    };
    let pairs: Vec<_> = t.iter().collect();
    assert_eq!(pairs.len(), 7);
    assert_eq!(pairs[0].0, "EarlyUpdate");
    assert!((pairs[0].1 - 1.0).abs() < 0.01);
    assert_eq!(pairs[6].0, "PostRender");
    assert!((pairs[6].1 - 7.0).abs() < 0.01);
}

#[test]
fn fixed_update_iterations_default() {
    let t = PhaseTimings::default();
    assert_eq!(t.fixed_update_iterations, 0);
}

#[test]
fn system_timing_thread_index_default() {
    let s = SystemTiming {
        name: "test".to_string(),
        phase: "Update".to_string(),
        duration_us: 100.0,
        thread_index: 0,
    };
    assert_eq!(s.thread_index, 0);
}

#[test]
fn frame_record_serialization() {
    let record = FrameRecord {
        frame_number: 42,
        total_us: 16666.0,
        phases: PhaseTimings::default(),
        systems: vec![SystemTiming {
            name: "movement".to_string(),
            phase: "Update".to_string(),
            duration_us: 150.0,
            thread_index: 0,
        }],
        spans: vec![],
        gpu_passes: vec![],
    };
    let json = serde_json::to_string(&record).unwrap();
    let deserialized: FrameRecord = serde_json::from_str(&json).unwrap();
    assert_eq!(deserialized.frame_number, 42);
    assert_eq!(deserialized.systems.len(), 1);
}
