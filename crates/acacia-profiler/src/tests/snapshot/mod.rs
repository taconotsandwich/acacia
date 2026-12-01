use std::time::Duration;

use super::*;
use crate::config::ProfilerTarget;
use crate::data::{CounterRecord, GaugeRecord, GpuPassTiming, PhaseTimings, ProfilerFrame, SpanRecord, SystemTiming};

#[test]
fn snapshot_serialization_roundtrip() {
    let snapshot = ProfilerSnapshot {
        target: ProfilerTarget::EditorViewport,
        summaries: vec![
            ProfilerFrameSummary {
                frame_number: 1,
                total_us: 1000.0,
            },
            ProfilerFrameSummary {
                frame_number: 2,
                total_us: 2000.0,
            },
        ],
        selected_frame: Some(ProfilerFrame {
            frame_number: 2,
            total_us: 2000.0,
            dropped_spans: 0,
            phases: PhaseTimings::default(),
            systems: vec![],
            spans: vec![],
            counters: vec![CounterRecord {
                name: "entities".to_string(),
                value: 12,
            }],
            gauges: vec![GaugeRecord {
                name: "fps".to_string(),
                value: 60.0,
            }],
            gpu_passes: vec![],
        }),
    };

    let json = serde_json::to_string(&snapshot).unwrap();
    let deserialized: ProfilerSnapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(deserialized, snapshot);
}

#[test]
fn snapshot_insta() {
    let snapshot = ProfilerSnapshot {
        target: ProfilerTarget::EditorViewport,
        summaries: vec![
            ProfilerFrameSummary {
                frame_number: 100,
                total_us: 16666.0,
            },
            ProfilerFrameSummary {
                frame_number: 101,
                total_us: 15500.0,
            },
            ProfilerFrameSummary {
                frame_number: 102,
                total_us: 18200.0,
            },
        ],
        selected_frame: Some(ProfilerFrame {
            frame_number: 101,
            total_us: 15500.0,
            dropped_spans: 0,
            phases: PhaseTimings {
                early_update: Duration::from_micros(50),
                fixed_update: Duration::from_micros(3000),
                update: Duration::from_micros(4000),
                late_update: Duration::from_micros(200),
                pre_render: Duration::from_micros(800),
                render: Duration::from_micros(7000),
                post_render: Duration::from_micros(450),
                fixed_update_iterations: 0,
            },
            systems: vec![
                SystemTiming {
                    name: "physics_step".into(),
                    phase: "FixedUpdate".into(),
                    start_us: 50.0,
                    duration_us: 2800.0,
                    thread_index: 0,
                    exclusive: true,
                },
                SystemTiming {
                    name: "movement".into(),
                    phase: "Update".into(),
                    start_us: 3050.0,
                    duration_us: 1500.0,
                    thread_index: 0,
                    exclusive: false,
                },
                SystemTiming {
                    name: "animation".into(),
                    phase: "Update".into(),
                    start_us: 4550.0,
                    duration_us: 2000.0,
                    thread_index: 0,
                    exclusive: false,
                },
            ],
            spans: vec![
                SpanRecord {
                    name: "ai_tick".into(),
                    start_us: 100.0,
                    duration_us: 900.0,
                    depth: 0,
                    thread_id: 0,
                },
                SpanRecord {
                    name: "pathfind".into(),
                    start_us: 150.0,
                    duration_us: 400.0,
                    depth: 1,
                    thread_id: 0,
                },
            ],
            counters: vec![],
            gauges: vec![],
            gpu_passes: vec![
                GpuPassTiming {
                    name: "shadow_pass".into(),
                    duration_us: 1200.0,
                },
                GpuPassTiming {
                    name: "main_pass".into(),
                    duration_us: 5000.0,
                },
            ],
        }),
    };
    insta::assert_json_snapshot!(snapshot);
}
