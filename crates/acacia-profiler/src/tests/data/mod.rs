use std::time::Duration;

use super::*;

#[test]
fn phase_timings_total() {
    let timings = PhaseTimings {
        early_update: Duration::from_micros(100),
        fixed_update: Duration::from_micros(200),
        update: Duration::from_micros(300),
        late_update: Duration::from_micros(50),
        pre_render: Duration::from_micros(150),
        render: Duration::from_micros(500),
        post_render: Duration::from_micros(100),
        fixed_update_iterations: 2,
    };
    assert_eq!(timings.total(), Duration::from_micros(1400));
    assert!((timings.total_us() - 1400.0).abs() < 1e-6);
}

#[test]
fn phase_timings_iter() {
    let timings = PhaseTimings {
        early_update: Duration::from_micros(10),
        fixed_update: Duration::from_micros(20),
        update: Duration::from_micros(30),
        late_update: Duration::from_micros(40),
        pre_render: Duration::from_micros(50),
        render: Duration::from_micros(60),
        post_render: Duration::from_micros(70),
        fixed_update_iterations: 1,
    };
    let collected: Vec<(&str, f64)> = timings.iter().collect();
    assert_eq!(collected.len(), 7);
    assert_eq!(collected[0].0, "EarlyUpdate");
    assert!((collected[0].1 - 10.0).abs() < 1e-6);
    assert_eq!(collected[6].0, "PostRender");
    assert!((collected[6].1 - 70.0).abs() < 1e-6);
}

#[test]
fn fixed_update_iterations_default() {
    assert_eq!(PhaseTimings::default().fixed_update_iterations, 0);
}

#[test]
fn system_timing_defaults_deserialize() {
    let json = r#"{"name":"physics","phase":"FixedUpdate","durationUs":42.0}"#;
    let parsed: SystemTiming = serde_json::from_str(json).unwrap();
    assert_eq!(parsed.start_us, 0.0);
    assert_eq!(parsed.thread_index, 0);
    assert!(!parsed.exclusive);
}

#[test]
fn profiler_frame_serialization() {
    let frame = ProfilerFrame {
        frame_number: 7,
        total_us: 1500.0,
        dropped_spans: 3,
        phases: PhaseTimings::default(),
        systems: vec![SystemTiming {
            name: "move".to_string(),
            phase: "Update".to_string(),
            start_us: 25.0,
            duration_us: 120.0,
            thread_index: 1,
            exclusive: false,
        }],
        spans: vec![SpanRecord {
            name: "work".to_string(),
            start_us: 30.0,
            duration_us: 50.0,
            depth: 0,
            thread_id: 99,
        }],
        counters: vec![CounterRecord {
            name: "draws".to_string(),
            value: 14,
        }],
        gauges: vec![GaugeRecord {
            name: "gpu.pso_hits".to_string(),
            value: 88.0,
        }],
        gpu_passes: vec![GpuPassTiming {
            name: "main".to_string(),
            duration_us: 400.0,
        }],
    };
    let json = serde_json::to_string(&frame).unwrap();
    let deserialized: ProfilerFrame = serde_json::from_str(&json).unwrap();
    assert_eq!(deserialized, frame);
}
